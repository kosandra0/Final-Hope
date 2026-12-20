//! Windows: advertises this PC and accepts connections from other devices.

use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, Weak},
    thread,
};

use windows::{
    Devices::Bluetooth::{
        BluetoothError,
        GenericAttributeProfile::{
            GattCharacteristicProperties, GattCommunicationStatus, GattLocalCharacteristic,
            GattLocalCharacteristicParameters, GattProtocolError, GattServiceProvider,
            GattServiceProviderAdvertisementStatus,
            GattServiceProviderAdvertisementStatusChangedEventArgs,
            GattServiceProviderAdvertisingParameters, GattSubscribedClient, GattWriteOption,
            GattWriteRequestedEventArgs,
        },
    },
    Foundation::TypedEventHandler,
    core::{GUID, IInspectable, Ref, Result},
};

use crate::{
    CALLER, Chunks, Dialer, FROM_SERVICE, Feeder, INFO, Instance, Name, OnStream, SERVICE, Stream,
    TO_SERVICE, address_at_end, pipe,
    windows_central::{HANDSHAKE_LIMIT, buffer, bytes, failed, lock},
};

const MAX_LINKS: usize = 4;
/// Numbers given by devices that have not opened a link yet.
const MAX_CALLERS: usize = 64;

/// Stops advertising when dropped, and ends the links.
pub struct Peripheral {
    provider: GattServiceProvider,
    shared: Arc<Shared>,
}

struct Shared {
    dialer: Arc<Dialer>,
    on_stream: OnStream,
    indications: GattLocalCharacteristic,
    /// By the name Windows gives each connected device. An ended link stays
    /// until its device stops listening, or it would look like a new one.
    links: Mutex<HashMap<String, Link>>,
    callers: Mutex<HashMap<String, Instance>>,
}

struct Link {
    feeder: Arc<Feeder>,
    /// What the device that opened it is known by.
    by: Vec<Name>,
}

impl Peripheral {
    pub fn start(dialer: &Arc<Dialer>, on_stream: &OnStream) -> Result<Self> {
        let created = GattServiceProvider::CreateAsync(GUID::from_u128(SERVICE))?.join()?;
        succeeded(created.Error()?)?;
        let provider = created.ServiceProvider()?;
        let service = provider.Service()?;
        let add = |id: u128, properties, value: Option<&[u8]>| -> Result<GattLocalCharacteristic> {
            let parameters = GattLocalCharacteristicParameters::new()?;
            parameters.SetCharacteristicProperties(properties)?;
            if let Some(value) = value {
                parameters.SetStaticValue(&buffer(value)?)?;
            }
            let created = service
                .CreateCharacteristicAsync(GUID::from_u128(id), &parameters)?
                .join()?;
            succeeded(created.Error()?)?;
            created.Characteristic()
        };
        add(
            INFO,
            GattCharacteristicProperties::Read,
            Some(&dialer.info()),
        )?;
        let caller = add(CALLER, GattCharacteristicProperties::Write, None)?;
        let incoming = add(
            TO_SERVICE,
            GattCharacteristicProperties::Write
                | GattCharacteristicProperties::WriteWithoutResponse,
            None,
        )?;
        let indications = add(
            FROM_SERVICE,
            GattCharacteristicProperties::Indicate | GattCharacteristicProperties::Notify,
            None,
        )?;
        let shared = Arc::new(Shared {
            dialer: Arc::clone(dialer),
            on_stream: Arc::clone(on_stream),
            indications: indications.clone(),
            links: Mutex::default(),
            callers: Mutex::default(),
        });
        on_write(&caller, &shared, Shared::introduced)?;
        on_write(&incoming, &shared, Shared::received)?;
        let listeners = Arc::downgrade(&shared);
        indications.SubscribedClientsChanged(&TypedEventHandler::new(
            move |_: Ref<GattLocalCharacteristic>, _: Ref<IInspectable>| {
                listeners
                    .upgrade()
                    .map_or(Ok(()), |shared| shared.listeners_changed())
            },
        ))?;
        // Older adapters have no room for the number in the advertisement.
        let numbering = Arc::clone(dialer);
        provider.AdvertisementStatusChanged(&TypedEventHandler::new(
            move |_: Ref<GattServiceProvider>,
                  args: Ref<GattServiceProviderAdvertisementStatusChangedEventArgs>| {
                if let Some(args) = args.as_ref() {
                    let whole = args.Status()? == GattServiceProviderAdvertisementStatus::Started;
                    numbering.set_numbered(whole);
                }
                Ok(())
            },
        ))?;
        let parameters = GattServiceProviderAdvertisingParameters::new()?;
        parameters.SetIsConnectable(true)?;
        parameters.SetIsDiscoverable(true)?;
        parameters.SetServiceData(&buffer(&dialer.own())?)?;
        let peripheral = Self { provider, shared };
        peripheral
            .provider
            .StartAdvertisingWithParameters(&parameters)?;
        Ok(peripheral)
    }
}

impl Drop for Peripheral {
    fn drop(&mut self) {
        let _ = self.provider.StopAdvertising();
        for link in lock(&self.shared.links).values() {
            link.feeder.end();
        }
    }
}

impl Shared {
    /// A device gives its number before it opens a link.
    fn introduced(&self, device: String, value: &[u8]) -> bool {
        let Ok(instance) = Instance::try_from(value) else {
            return false;
        };
        let mut callers = lock(&self.callers);
        if callers.len() >= MAX_CALLERS {
            callers.clear();
        }
        callers.insert(device, instance);
        true
    }

    fn received(&self, device: String, value: &[u8]) -> bool {
        let feeder = lock(&self.links)
            .get(&device)
            .map(|link| Arc::clone(&link.feeder));
        feeder.is_some_and(|feeder| feeder.push(value))
    }

    /// Turning on indications opens a link, and turning them off ends it.
    fn listeners_changed(self: &Arc<Self>) -> Result<()> {
        let mut now = HashMap::new();
        for client in self.indications.SubscribedClients()? {
            now.insert(device_name(&client)?, client);
        }
        let mut links = lock(&self.links);
        links.retain(|device, link| {
            let stays = now.contains_key(device);
            if !stays {
                link.feeder.end();
                self.dialer.call_ended(&link.by);
            }
            stays
        });
        for (device, client) in now {
            if links.contains_key(&device) || links.len() >= MAX_LINKS {
                continue;
            }
            let (feeder, incoming) = pipe(HANDSHAKE_LIMIT);
            let feeder = Arc::new(feeder);
            let number = lock(&self.callers).remove(&device).map(Name::Number);
            let address = address_at_end(&device).map(Name::Address);
            let by: Vec<_> = number.into_iter().chain(address).collect();
            self.dialer.called(&by);
            links.insert(
                device,
                Link {
                    feeder: Arc::clone(&feeder),
                    by,
                },
            );
            let shared = Arc::downgrade(self);
            let on_stream = Arc::clone(&self.on_stream);
            let size = usize::from(client.MaxNotificationSize()?);
            let (writing, closing) = (client.clone(), client);
            let closer = Weak::clone(&shared);
            let stream = Stream {
                incoming,
                writer: Box::new(Chunks {
                    size,
                    send: move |chunk: &[u8], _| {
                        indicate(&shared, &writing, chunk).map_err(io::Error::other)
                    },
                }),
                close: Arc::new(move || {
                    feeder.end();
                    // Windows can't drop the other device, so tell it to leave.
                    let _ = indicate(&closer, &closing, &[]);
                }),
                opened_by_us: false,
            };
            thread::spawn(move || on_stream(stream));
        }
        Ok(())
    }
}

fn indicate(shared: &Weak<Shared>, client: &GattSubscribedClient, value: &[u8]) -> Result<()> {
    let shared = shared.upgrade().ok_or_else(failed)?;
    let sent = shared
        .indications
        .NotifyValueForSubscribedClientAsync(&buffer(value)?, client)?
        .join()?;
    if sent.Status()? == GattCommunicationStatus::Success {
        Ok(())
    } else {
        Err(failed())
    }
}

fn device_name(client: &GattSubscribedClient) -> Result<String> {
    Ok(client.Session()?.DeviceId()?.Id()?.to_string())
}

/// Calls `take` with the device and the value. It returns whether to accept it.
fn on_write(
    characteristic: &GattLocalCharacteristic,
    shared: &Arc<Shared>,
    take: fn(&Shared, String, &[u8]) -> bool,
) -> Result<()> {
    let shared = Arc::downgrade(shared);
    characteristic.WriteRequested(&TypedEventHandler::new(
        move |_: Ref<GattLocalCharacteristic>, args: Ref<GattWriteRequestedEventArgs>| {
            let (Some(args), Some(shared)) = (args.as_ref(), shared.upgrade()) else {
                return Ok(());
            };
            let deferral = args.GetDeferral()?;
            let answer = || -> Result<()> {
                let device = args.Session()?.DeviceId()?.Id()?.to_string();
                let request = args.GetRequestAsync()?.join()?;
                let whole = request.Offset()? == 0;
                let taken = whole && take(&shared, device, &bytes(&request.Value()?)?);
                if request.Option()? == GattWriteOption::WriteWithoutResponse {
                    Ok(())
                } else if taken {
                    request.Respond()
                } else {
                    request.RespondWithProtocolError(GattProtocolError::UnlikelyError()?)
                }
            };
            let answered = answer();
            deferral.Complete()?;
            answered
        },
    ))?;
    Ok(())
}

fn succeeded(error: BluetoothError) -> Result<()> {
    if error == BluetoothError::Success {
        Ok(())
    } else {
        Err(failed())
    }
}
