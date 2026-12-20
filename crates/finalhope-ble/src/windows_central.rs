//! The Windows side: finds advertising devices and connects to them.

use std::{
    collections::HashMap,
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
                GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue,
                GattCommunicationStatus, GattDeviceService, GattSession, GattWriteOption,
            },
        },
        Radios::RadioState,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    core::{Error, GUID, HRESULT, Result},
};

use crate::{
    Chunks, FROM_SERVICE, Feeder, INFO, INSTANCE_BYTES, Instance, OnStream, PROFILE_VERSION,
    Problem, Radio, Running, SERVICE, Stream, TO_SERVICE, pipe,
};

/// "Service Data - 128-bit UUID" in the Bluetooth list of assigned numbers.
const SERVICE_DATA: u8 = 0x21;
const MAX_KNOWN: usize = 256;
const MAX_LINKS: usize = 4;
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(20);
/// A link that lasted this long worked, so dial again without a long wait.
const WORKED: Duration = Duration::from_secs(30);
const FIRST_WAIT: Duration = Duration::from_secs(3);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

pub struct WindowsCentral;

struct Known {
    active: bool,
    failures: u32,
    next_dial: Instant,
}

struct Shared {
    known: Mutex<HashMap<Instance, Known>>,
    /// Windows connects more reliably to one device at a time.
    dialing: Mutex<()>,
    on_stream: OnStream,
}

struct Central {
    watcher: BluetoothLEAdvertisementWatcher,
    /// Found devices are ignored once this is gone.
    _shared: Arc<Shared>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed() -> Error {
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

impl Radio for WindowsCentral {
    fn start(&self, on_stream: OnStream) -> std::result::Result<Arc<dyn Running>, Problem> {
        if let Some(problem) = radio_problem() {
            return Err(problem);
        }
        let shared = Arc::new(Shared {
            known: Mutex::new(HashMap::new()),
            dialing: Mutex::new(()),
            on_stream,
        });
        let watcher = watch(&shared).map_err(|_| Problem::Failed)?;
        Ok(Arc::new(Central {
            watcher,
            _shared: shared,
        }))
    }
}

impl Running for Central {
    fn problem(&self) -> Option<Problem> {
        radio_problem().or_else(|| {
            let status = self.watcher.Status();
            let working = matches!(
                status,
                Ok(BluetoothLEAdvertisementWatcherStatus::Started
                    | BluetoothLEAdvertisementWatcherStatus::Created)
            );
            (!working).then_some(Problem::Failed)
        })
    }
}

impl Drop for Central {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
    }
}

fn watch(shared: &Arc<Shared>) -> Result<BluetoothLEAdvertisementWatcher> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
    let pattern = BluetoothLEAdvertisementBytePattern::Create(
        SERVICE_DATA,
        0,
        &buffer(&SERVICE.to_le_bytes())?,
    )?;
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
    for section in args.Advertisement()?.GetSectionsByType(SERVICE_DATA)? {
        let data = bytes(&section.Data()?)?;
        let Some(Ok(instance)) = data
            .strip_prefix(SERVICE.to_le_bytes().as_slice())
            .map(<[u8; INSTANCE_BYTES]>::try_from)
        else {
            continue;
        };
        if claim(shared, instance) {
            let shared = Arc::downgrade(shared);
            let (address, kind) = (args.BluetoothAddress()?, args.BluetoothAddressType()?);
            thread::spawn(move || run(&shared, instance, address, kind));
        }
    }
    Ok(())
}

/// Decides whether to dial now, and if so marks the device as in use.
fn claim(shared: &Shared, instance: Instance) -> bool {
    let now = Instant::now();
    let mut known = lock(&shared.known);
    if known.values().filter(|device| device.active).count() >= MAX_LINKS {
        return false;
    }
    if known.len() >= MAX_KNOWN && !known.contains_key(&instance) {
        known.retain(|_, device| device.active);
    }
    let device = known.entry(instance).or_insert(Known {
        active: false,
        failures: 0,
        next_dial: now,
    });
    let dial = !device.active && now >= device.next_dial;
    device.active |= dial;
    dial
}

fn run(shared: &Weak<Shared>, instance: Instance, address: u64, kind: BluetoothAddressType) {
    let Some(running) = shared.upgrade() else {
        return;
    };
    let opened = {
        let _turn = lock(&running.dialing);
        open(address, kind)
    };
    let on_stream = Arc::clone(&running.on_stream);
    // A long link must not keep the scanner alive after it was turned off.
    drop(running);
    let started = Instant::now();
    if let Ok(stream) = opened {
        on_stream(stream);
    }
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let mut known = lock(&shared.known);
    if let Some(device) = known.get_mut(&instance) {
        device.active = false;
        device.failures = if started.elapsed() >= WORKED {
            0
        } else {
            device.failures.saturating_add(1)
        };
        let wait = FIRST_WAIT * 2_u32.pow(device.failures.min(5));
        device.next_dial = Instant::now() + wait.min(LONGEST_WAIT);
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

fn open(address: u64, kind: BluetoothAddressType) -> Result<Stream> {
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
    if bytes(&info.Value()?)?.first() != Some(&PROFILE_VERSION) {
        return Err(failed());
    }
    let outgoing = characteristic(TO_SERVICE)?;
    let indications = characteristic(FROM_SERVICE)?;

    let (feeder, incoming) = pipe(HANDSHAKE_LIMIT);
    let feeder = Arc::new(feeder);
    listen(&connection.device, &indications, &feeder)?;
    *lock(&connection.indications) = Some(indications.clone());
    let status = indications
        .WriteClientCharacteristicConfigurationDescriptorAsync(
            GattClientCharacteristicConfigurationDescriptorValue::Indicate,
        )?
        .join()?;
    check(status)?;

    // Three bytes of each packet name the operation and the characteristic.
    let size = usize::from(session.MaxPduSize()?).saturating_sub(3);
    let writer = Chunks {
        size,
        send: move |chunk: &[u8]| write(&outgoing, chunk).map_err(io::Error::other),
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

fn write(to: &GattCharacteristic, chunk: &[u8]) -> Result<()> {
    let status = to
        .WriteValueWithOptionAsync(&buffer(chunk)?, GattWriteOption::WriteWithResponse)?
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

fn buffer(bytes: &[u8]) -> Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

fn bytes(buffer: &IBuffer) -> Result<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    if !bytes.is_empty() {
        DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    }
    Ok(bytes)
}
