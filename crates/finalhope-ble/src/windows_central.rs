//! Windows: finds advertising devices and connects to them.

use std::{
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    thread,
    time::{Duration, Instant},
};

use windows::{
    Devices::{
        Bluetooth::{
            Advertisement::{
                BluetoothLEAdvertisementBytePattern, BluetoothLEAdvertisementReceivedEventArgs,
                BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementWatcherStatus,
                BluetoothLEScanningMode,
            },
            BluetoothAdapter, BluetoothAddressType, BluetoothCacheMode, BluetoothConnectionStatus,
            BluetoothLEDevice,
            GenericAttributeProfile::{
                GattCharacteristic, GattCharacteristicProperties,
                GattClientCharacteristicConfigurationDescriptorValue, GattCommunicationStatus,
                GattDeviceService, GattSession, GattWriteOption,
            },
        },
        Radios::{Radio as SystemRadio, RadioAccessStatus, RadioState},
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    core::{Error, GUID, HRESULT, Result},
};

use crate::{
    CALLER, Chunks, Dialer, FROM_SERVICE, Feeder, INFO, INSTANCE_BYTES, Name, OnStream, Problem,
    Radio, Running, SERVICE, Stream, TO_SERVICE, pipe, windows_peripheral::Peripheral,
};

/// From the Bluetooth list of assigned numbers, for 128-bit UUIDs: "Service Data"
/// and "Complete List of Service Class UUIDs".
const SERVICE_DATA: u8 = 0x21;
const SERVICE_LIST: u8 = 0x07;
pub(crate) const HANDSHAKE_LIMIT: Duration = Duration::from_secs(20);

/// Which sides of a link this PC takes. Tests use one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Roles {
    Both,
    OnlyFind,
    OnlyBeFound,
}

pub struct WindowsRadio(pub Roles);

struct Shared {
    dialer: Arc<Dialer>,
    /// Windows connects more reliably to one device at a time.
    dialing: Mutex<()>,
    on_stream: OnStream,
}

struct Both {
    _peripheral: Option<Peripheral>,
    central: Option<Central>,
}

struct Central {
    /// Whether the watchers were told to run.
    searching: Mutex<bool>,
    /// One for each kind of advertisement, because a watcher has one filter.
    watchers: [BluetoothLEAdvertisementWatcher; 2],
    /// Found devices are ignored once this is gone.
    shared: Arc<Shared>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn failed() -> Error {
    const E_FAIL: HRESULT = HRESULT(0x8000_4005_u32 as i32);
    Error::from_hresult(E_FAIL)
}

fn radio_problem() -> Option<Problem> {
    let check = || -> Result<Option<Problem>> {
        let adapter = BluetoothAdapter::GetDefaultAsync()?.join()?;
        if !adapter.IsLowEnergySupported()? || !adapter.IsCentralRoleSupported()? {
            return Ok(Some(Problem::Unsupported));
        }
        let on = adapter.GetRadioAsync()?.join()?.State()? == RadioState::On;
        Ok((!on).then_some(Problem::TurnedOff))
    };
    // Windows returns nothing at all when there is no adapter.
    check().unwrap_or(Some(Problem::Unsupported))
}

/// Turns Bluetooth on if Windows lets apps do that. The person asked for it.
pub fn turn_on() {
    let turn = || -> Result<()> {
        if SystemRadio::RequestAccessAsync()?.join()? == RadioAccessStatus::Allowed {
            let radio = BluetoothAdapter::GetDefaultAsync()?
                .join()?
                .GetRadioAsync()?
                .join()?;
            if radio.State()? != RadioState::On {
                radio.SetStateAsync(RadioState::On)?.join()?;
            }
        }
        Ok(())
    };
    // If it fails, the app keeps saying that Bluetooth is turned off.
    let _ = turn();
}

impl Radio for WindowsRadio {
    fn start(&self, on_stream: OnStream) -> std::result::Result<Arc<dyn Running>, Problem> {
        if let Some(problem) = radio_problem() {
            return Err(problem);
        }
        let mut own = [0; INSTANCE_BYTES];
        getrandom::fill(&mut own).map_err(|_| Problem::Failed)?;
        let dialer = Arc::new(Dialer::new(own, false));
        // Some adapters can't be found by others. Finding them still works.
        let peripheral = match self.0 {
            Roles::OnlyFind => None,
            _ => Peripheral::start(&dialer, &on_stream).ok(),
        };
        let shared = Arc::new(Shared {
            dialer,
            dialing: Mutex::new(()),
            on_stream,
        });
        let central = match self.0 {
            Roles::OnlyBeFound if peripheral.is_none() => return Err(Problem::Failed),
            Roles::OnlyBeFound => None,
            _ => Some(Central {
                watchers: [
                    watch(&shared, SERVICE_DATA).map_err(|_| Problem::Failed)?,
                    watch(&shared, SERVICE_LIST).map_err(|_| Problem::Failed)?,
                ],
                searching: Mutex::new(true),
                shared,
            }),
        };
        Ok(Arc::new(Both {
            _peripheral: peripheral,
            central,
        }))
    }
}

impl Running for Both {
    fn problem(&self) -> Option<Problem> {
        radio_problem().or_else(|| {
            let working = self.central.as_ref()?.keep_searching();
            (!working).then_some(Problem::Failed)
        })
    }
}

impl Central {
    /// Pauses and resumes searching. Returns false if that does not work.
    fn keep_searching(&self) -> bool {
        let mut searching = lock(&self.searching);
        let wanted = self.shared.dialer.searches();
        if *searching != wanted {
            *searching = wanted;
            return self.watchers.iter().all(|watcher| {
                let changed = if wanted {
                    watcher.Start()
                } else {
                    watcher.Stop()
                };
                changed.is_ok()
            });
        }
        let failed = |watcher: &BluetoothLEAdvertisementWatcher| {
            let status = watcher.Status();
            status.is_err()
                || status == Ok(BluetoothLEAdvertisementWatcherStatus::Aborted)
                || (wanted && status == Ok(BluetoothLEAdvertisementWatcherStatus::Stopped))
        };
        !self.watchers.iter().any(failed)
    }
}

impl Drop for Central {
    fn drop(&mut self) {
        for watcher in &self.watchers {
            let _ = watcher.Stop();
        }
    }
}

fn watch(shared: &Arc<Shared>, section: u8) -> Result<BluetoothLEAdvertisementWatcher> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
    let pattern =
        BluetoothLEAdvertisementBytePattern::Create(section, 0, &buffer(&SERVICE.to_le_bytes())?)?;
    watcher
        .AdvertisementFilter()?
        .BytePatterns()?
        .Append(&pattern)?;
    let shared = Arc::downgrade(shared);
    watcher.Received(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            if let (Some(shared), Some(args)) = (shared.upgrade(), args.as_ref()) {
                let _ = found(&shared, args);
            }
            Ok(())
        },
    ))?;
    watcher.Start()?;
    Ok(watcher)
}

fn found(shared: &Arc<Shared>, args: &BluetoothLEAdvertisementReceivedEventArgs) -> Result<()> {
    let address = args.BluetoothAddress()?;
    let [_, _, short @ ..] = address.to_be_bytes();
    let mut name = Name::Address(short);
    for section in args.Advertisement()?.GetSectionsByType(SERVICE_DATA)? {
        let data = bytes(&section.Data()?)?;
        let Some(Ok(instance)) = data
            .strip_prefix(SERVICE.to_le_bytes().as_slice())
            .map(<[u8; INSTANCE_BYTES]>::try_from)
        else {
            continue;
        };
        name = Name::Number(instance);
    }
    if shared.dialer.claim(name) {
        let shared = Arc::downgrade(shared);
        let kind = args.BluetoothAddressType()?;
        thread::spawn(move || run(&shared, name, address, kind));
    }
    Ok(())
}

fn run(shared: &Weak<Shared>, name: Name, address: u64, kind: BluetoothAddressType) {
    let Some(running) = shared.upgrade() else {
        return;
    };
    let opened = {
        let _turn = lock(&running.dialing);
        open(address, kind, name, &running.dialer)
    };
    let on_stream = Arc::clone(&running.on_stream);
    // A long link must not keep the scanner alive after it was turned off.
    drop(running);
    let started = Instant::now();
    if let Ok(stream) = opened {
        on_stream(stream);
    }
    if let Some(shared) = shared.upgrade() {
        shared.dialer.finished(name, started.elapsed());
    }
}

/// Everything Windows keeps the connection open for.
struct Connection {
    device: BluetoothLEDevice,
    service: Mutex<Option<(GattDeviceService, GattSession)>>,
    /// Windows stops reporting values once the object they were asked from is gone.
    indications: Mutex<Option<GattCharacteristic>>,
}

impl Connection {
    fn close(&self) {
        lock(&self.indications).take();
        if let Some((service, session)) = lock(&self.service).take() {
            let _ = session.Close();
            let _ = service.Close();
        }
        let _ = self.device.Close();
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.close();
    }
}

fn open(address: u64, kind: BluetoothAddressType, name: Name, dialer: &Dialer) -> Result<Stream> {
    let device =
        BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(address, kind)?
            .join()?;
    let connection = Arc::new(Connection {
        device,
        service: Mutex::new(None),
        indications: Mutex::new(None),
    });
    // Windows must not answer from memory: the app may have restarted.
    let services = connection
        .device
        .GetGattServicesForUuidWithCacheModeAsync(
            GUID::from_u128(SERVICE),
            BluetoothCacheMode::Uncached,
        )?
        .join()?;
    check(services.Status()?)?;
    let service = services.Services()?.GetAt(0)?;
    let session = service.Session()?;
    session.SetMaintainConnection(true)?;
    *lock(&connection.service) = Some((service.clone(), session.clone()));

    let characteristic = |id: u128| -> Result<GattCharacteristic> {
        let found = service
            .GetCharacteristicsForUuidWithCacheModeAsync(
                GUID::from_u128(id),
                BluetoothCacheMode::Uncached,
            )?
            .join()?;
        check(found.Status()?)?;
        found.Characteristics()?.GetAt(0)
    };
    let info = characteristic(INFO)?
        .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?
        .join()?;
    check(info.Status()?)?;
    if !dialer.accepts(name, &bytes(&info.Value()?)?) {
        return Err(failed());
    }
    // Version 1.0.0 does not have this one, and never searches either.
    if let Ok(caller) = characteristic(CALLER) {
        write(&caller, &dialer.own(), true)?;
    }
    let outgoing = characteristic(TO_SERVICE)?;
    let indications = characteristic(FROM_SERVICE)?;

    // Version 1.0.0 can do neither.
    let quick_out = outgoing
        .CharacteristicProperties()?
        .contains(GattCharacteristicProperties::WriteWithoutResponse);
    let quick_in = indications
        .CharacteristicProperties()?
        .contains(GattCharacteristicProperties::Notify);

    let (feeder, incoming) = pipe(HANDSHAKE_LIMIT);
    let feeder = Arc::new(feeder);
    listen(&connection.device, &indications, &feeder)?;
    *lock(&connection.indications) = Some(indications.clone());
    let status = indications
        .WriteClientCharacteristicConfigurationDescriptorAsync(if quick_in {
            GattClientCharacteristicConfigurationDescriptorValue::Notify
        } else {
            GattClientCharacteristicConfigurationDescriptorValue::Indicate
        })?
        .join()?;
    check(status)?;

    // Three bytes of each packet name the operation and the characteristic.
    let size = usize::from(session.MaxPduSize()?).saturating_sub(3);
    let writer = Chunks {
        size,
        send: move |chunk: &[u8], confirm| {
            write(&outgoing, chunk, confirm || !quick_out).map_err(io::Error::other)
        },
    };
    let close = move || {
        feeder.end();
        connection.close();
    };
    Ok(Stream {
        incoming,
        writer: Box::new(writer),
        close: Arc::new(close),
        opened_by_us: true,
    })
}

fn listen(
    device: &BluetoothLEDevice,
    indications: &GattCharacteristic,
    feeder: &Arc<Feeder>,
) -> Result<()> {
    let receiving = Arc::clone(feeder);
    indications.ValueChanged(&TypedEventHandler::new(
        move |_,
              args: windows::core::Ref<
            windows::Devices::Bluetooth::GenericAttributeProfile::GattValueChangedEventArgs,
        >| {
            if let Some(args) = args.as_ref() {
                receiving.push(&bytes(&args.CharacteristicValue()?)?);
            }
            Ok(())
        },
    ))?;
    let ending = Arc::clone(feeder);
    device.ConnectionStatusChanged(&TypedEventHandler::new(
        move |device: windows::core::Ref<BluetoothLEDevice>, _| {
            if let Some(device) = device.as_ref()
                && device.ConnectionStatus()? == BluetoothConnectionStatus::Disconnected
            {
                ending.end();
            }
            Ok(())
        },
    ))?;
    Ok(())
}

fn write(to: &GattCharacteristic, chunk: &[u8], confirm: bool) -> Result<()> {
    let option = if confirm {
        GattWriteOption::WriteWithResponse
    } else {
        GattWriteOption::WriteWithoutResponse
    };
    let status = to
        .WriteValueWithOptionAsync(&buffer(chunk)?, option)?
        .join()?;
    check(status)
}

fn check(status: GattCommunicationStatus) -> Result<()> {
    if status == GattCommunicationStatus::Success {
        Ok(())
    } else {
        Err(failed())
    }
}

pub(crate) fn buffer(bytes: &[u8]) -> Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

pub(crate) fn bytes(buffer: &IBuffer) -> Result<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    if !bytes.is_empty() {
        DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    }
    Ok(bytes)
}
