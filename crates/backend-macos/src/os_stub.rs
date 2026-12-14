//! The real OS calls (macOS only): AppleSMC over IOKit, Mach host statistics, sysctl,
//! IORegistry and IOReport. Hand-declared FFI, no extra crates. Everything else in the crate is
//! plain Rust behind the traits in `os.rs`.
#![allow(non_camel_case_types, non_upper_case_globals)]

use std::ffi::{c_char, c_void, CString};
use std::io;
use std::ptr;

use siliconfan_core::sysinfo::CoreType;

use crate::dvfs::{self, State};
use crate::os::*;

// ---------------------------------------------------------------- CoreFoundation / IOKit FFI

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFMutableDictionaryRef = *mut c_void;
type CFArrayRef = *const c_void;
type CFDataRef = *const c_void;
type CFNumberRef = *const c_void;
type CFIndex = isize;
type kern_return_t = i32;
type mach_port_t = u32;
type io_object_t = mach_port_t;

const kCFStringEncodingUTF8: u32 = 0x0800_0100;
const kCFNumberSInt64Type: isize = 4;
const kIOMainPortDefault: mach_port_t = 0;
const kIORegistryIterateRecursively: u32 = 1;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFDataGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFStringCreateWithCString(alloc: CFTypeRef, s: *const c_char, enc: u32) -> CFStringRef;
    fn CFStringGetCString(s: CFStringRef, buf: *mut c_char, len: CFIndex, enc: u32) -> bool;
    fn CFDataGetLength(d: CFDataRef) -> CFIndex;
    fn CFDataGetBytePtr(d: CFDataRef) -> *const u8;
    fn CFNumberGetValue(n: CFNumberRef, ty: isize, out: *mut c_void) -> bool;
    fn CFDictionaryGetValue(d: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    fn CFArrayGetCount(a: CFArrayRef) -> CFIndex;
    fn CFArrayGetValueAtIndex(a: CFArrayRef, i: CFIndex) -> CFTypeRef;
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CFMutableDictionaryRef;
    fn IOServiceGetMatchingService(main: mach_port_t, matching: CFDictionaryRef) -> io_object_t;
    fn IOServiceOpen(service: io_object_t, task: mach_port_t, ty: u32, conn: *mut u32) -> kern_return_t;
    fn IOServiceClose(conn: u32) -> kern_return_t;
    fn IOObjectRelease(o: io_object_t) -> kern_return_t;
    fn IOConnectCallStructMethod(conn: u32, selector: u32, input: *const c_void, in_size: usize, output: *mut c_void, out_size: *mut usize) -> kern_return_t;
    fn IORegistryEntryFromPath(main: mach_port_t, path: *const c_char) -> io_object_t;
    fn IORegistryEntryCreateCFProperty(entry: io_object_t, key: CFStringRef, alloc: CFTypeRef, opts: u32) -> CFTypeRef;
    fn IORegistryEntrySearchCFProperty(entry: io_object_t, plane: *const c_char, key: CFStringRef, alloc: CFTypeRef, opts: u32) -> CFTypeRef;
}

extern "C" {
    static mach_task_self_: mach_port_t;
    fn mach_host_self() -> mach_port_t;
    fn host_processor_info(host: mach_port_t, flavor: i32, count: *mut u32, info: *mut *mut i32, info_count: *mut u32) -> kern_return_t;
    fn host_statistics64(host: mach_port_t, flavor: i32, info: *mut i32, count: *mut u32) -> kern_return_t;
    fn host_page_size(host: mach_port_t, size: *mut usize) -> kern_return_t;
    fn vm_deallocate(task: mach_port_t, addr: usize, size: usize) -> kern_return_t;
    fn mach_port_deallocate(task: mach_port_t, name: mach_port_t) -> kern_return_t;
    fn sysctlbyname(name: *const c_char, old: *mut c_void, oldlen: *mut usize, new: *const c_void, newlen: usize) -> i32;
}

/// An owned CF object, released on drop.
struct Cf(CFTypeRef);

impl Cf {
    fn new(p: CFTypeRef) -> Option<Cf> {
        (!p.is_null()).then_some(Cf(p))
    }
    fn string(s: &str) -> Cf {
        let c = CString::new(s).expect("no NUL in CF strings");
        Cf(unsafe { CFStringCreateWithCString(ptr::null(), c.as_ptr(), kCFStringEncodingUTF8) })
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

fn cf_str(s: CFStringRef) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let mut buf = [0 as c_char; 256];
    unsafe { CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as CFIndex, kCFStringEncodingUTF8) }
        .then(|| unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned())
}

/// Bytes of a CFData (borrowed object).
fn cf_data(d: CFTypeRef) -> Option<Vec<u8>> {
    if d.is_null() || unsafe { CFGetTypeID(d) != CFDataGetTypeID() } {
        return None;
    }
    let n = unsafe { CFDataGetLength(d) } as usize;
    let p = unsafe { CFDataGetBytePtr(d) };
    Some(if n == 0 || p.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(p, n) }.to_vec() })
}

fn cf_i64(n: CFTypeRef) -> Option<i64> {
    if n.is_null() || unsafe { CFGetTypeID(n) != CFNumberGetTypeID() } {
        return None;
    }
    let mut v: i64 = 0;
    unsafe { CFNumberGetValue(n, kCFNumberSInt64Type, &mut v as *mut i64 as *mut c_void) }.then_some(v)
}

/// An owned IOKit object, released on drop.
struct IoObj(io_object_t);

impl Drop for IoObj {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { IOObjectRelease(self.0) };
        }
    }
}

fn registry_path(path: &str) -> Option<IoObj> {
    let c = CString::new(path).ok()?;
    let e = unsafe { IORegistryEntryFromPath(kIOMainPortDefault, c.as_ptr()) };
    (e != 0).then_some(IoObj(e))
}

fn service(class: &str) -> Option<IoObj> {
    let c = CString::new(class).ok()?;
    // IOServiceGetMatchingService consumes the matching dictionary.
    let s = unsafe { IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching(c.as_ptr())) };
    (s != 0).then_some(IoObj(s))
}

fn property(e: &IoObj, key: &str) -> Option<Cf> {
    let k = Cf::string(key);
    Cf::new(unsafe { IORegistryEntryCreateCFProperty(e.0, k.0, ptr::null(), 0) })
}

/// The property on `e`, else on the first descendant in the IOService plane that has it.
fn search_property(e: &IoObj, key: &str) -> Option<Cf> {
    let k = Cf::string(key);
    let plane = c"IOService";
    Cf::new(unsafe { IORegistryEntrySearchCFProperty(e.0, plane.as_ptr(), k.0, ptr::null(), kIORegistryIterateRecursively) })
}

fn kerr(what: &str, kr: kern_return_t) -> io::Error {
    io::Error::other(format!("{what} failed (kern_return {kr:#x})"))
}

// ---------------------------------------------------------------- AppleSMC

/// `SMCKeyData_t`: the 80-byte struct AppleSMC's selector 2 takes and returns.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcVers {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcPLimit {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    mem: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyInfo {
    data_size: u32,
    data_type: u32,
    data_attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyData {
    key: u32,
    vers: SmcVers,
    p_limit: SmcPLimit,
    key_info: SmcKeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

const _: () = assert!(std::mem::size_of::<SmcKeyData>() == 80);

const SMC_SELECTOR: u32 = 2;
const CMD_READ: u8 = 5;
const CMD_WRITE: u8 = 6;
const CMD_KEY_AT: u8 = 8;
const CMD_KEY_INFO: u8 = 9;

/// One AppleSMC user client; closed on drop. Reading needs no root; writing does.
pub struct RealSmc {
    conn: u32,
}

impl RealSmc {
    pub fn open() -> io::Result<RealSmc> {
        let svc = service("AppleSMC").ok_or_else(|| io::Error::other("no AppleSMC service"))?;
        let mut conn = 0u32;
        let kr = unsafe { IOServiceOpen(svc.0, mach_task_self_, 0, &mut conn) };
        if kr != 0 {
            return Err(kerr("IOServiceOpen(AppleSMC)", kr));
        }
        Ok(RealSmc { conn })
    }

    fn call(&mut self, input: &SmcKeyData) -> io::Result<SmcKeyData> {
        let mut out = SmcKeyData::default();
        let mut out_size = std::mem::size_of::<SmcKeyData>();
        let kr = unsafe {
            IOConnectCallStructMethod(
                self.conn,
                SMC_SELECTOR,
                input as *const SmcKeyData as *const c_void,
                std::mem::size_of::<SmcKeyData>(),
                &mut out as *mut SmcKeyData as *mut c_void,
                &mut out_size,
            )
        };
        if kr != 0 {
            return Err(kerr("AppleSMC call", kr));
        }
        if out.result != 0 {
            let key = input.key.to_be_bytes();
            return Err(io::Error::other(format!("SMC {} (command {}): result {}", String::from_utf8_lossy(&key), input.data8, out.result)));
        }
        Ok(out)
    }
}

// The connection is a Mach port name, usable from any thread.
unsafe impl Send for RealSmc {}

impl Drop for RealSmc {
    fn drop(&mut self) {
        unsafe { IOServiceClose(self.conn) };
    }
}

impl SmcIo for RealSmc {
    fn key_count(&mut self) -> io::Result<u32> {
        let b = self.read_bytes(*b"#KEY", 4)?;
        let b: [u8; 4] = b.as_slice().try_into().map_err(|_| io::Error::other("#KEY: expected 4 bytes"))?;
        Ok(u32::from_be_bytes(b))
    }

    fn key_at(&mut self, index: u32) -> io::Result<[u8; 4]> {
        let out = self.call(&SmcKeyData { data8: CMD_KEY_AT, data32: index, ..Default::default() })?;
        Ok(out.key.to_be_bytes())
    }

    fn key_info(&mut self, key: [u8; 4]) -> io::Result<KeyInfo> {
        let out = self.call(&SmcKeyData { key: u32::from_be_bytes(key), data8: CMD_KEY_INFO, ..Default::default() })?;
        Ok(KeyInfo { size: out.key_info.data_size as u8, ty: out.key_info.data_type.to_be_bytes(), attr: out.key_info.data_attributes })
    }

    fn read_bytes(&mut self, key: [u8; 4], size: u8) -> io::Result<Vec<u8>> {
        let size = size.min(32);
        let input = SmcKeyData {
            key: u32::from_be_bytes(key),
            key_info: SmcKeyInfo { data_size: size as u32, ..Default::default() },
            data8: CMD_READ,
            ..Default::default()
        };
        let out = self.call(&input)?;
        Ok(out.bytes[..size as usize].to_vec())
    }

    fn write_bytes(&mut self, key: [u8; 4], bytes: &[u8]) -> io::Result<()> {
        if bytes.len() > 32 {
            return Err(io::Error::other("SMC write longer than 32 bytes"));
        }
        let mut input = SmcKeyData {
            key: u32::from_be_bytes(key),
            key_info: SmcKeyInfo { data_size: bytes.len() as u32, ..Default::default() },
            data8: CMD_WRITE,
            ..Default::default()
        };
        input.bytes[..bytes.len()].copy_from_slice(bytes);
        self.call(&input).map(|_| ())
    }
}

// ---------------------------------------------------------------- IOReport FFI

type IOReportSubscriptionRef = *const c_void;

#[link(name = "IOReport")]
extern "C" {
    fn IOReportCopyChannelsInGroup(group: CFStringRef, subgroup: CFStringRef, a: u64, b: u64, c: u64) -> CFMutableDictionaryRef;
    fn IOReportMergeChannels(a: CFMutableDictionaryRef, b: CFMutableDictionaryRef, nil: CFTypeRef);
    fn IOReportCreateSubscription(a: *const c_void, chans: CFMutableDictionaryRef, out: *mut CFMutableDictionaryRef, d: u64, nil: CFTypeRef) -> IOReportSubscriptionRef;
    fn IOReportCreateSamples(sub: IOReportSubscriptionRef, chans: CFMutableDictionaryRef, nil: CFTypeRef) -> CFDictionaryRef;
    fn IOReportCreateSamplesDelta(a: CFDictionaryRef, b: CFDictionaryRef, nil: CFTypeRef) -> CFDictionaryRef;
    fn IOReportChannelGetSubGroup(ch: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetChannelName(ch: CFDictionaryRef) -> CFStringRef;
    fn IOReportStateGetCount(ch: CFDictionaryRef) -> i32;
    fn IOReportStateGetNameForIndex(ch: CFDictionaryRef, i: i32) -> CFStringRef;
    fn IOReportStateGetResidency(ch: CFDictionaryRef, i: i32) -> i64;
    fn IOReportChannelGetFormat(ch: CFDictionaryRef) -> u8;
    fn IOReportCopyAllChannels(a: u64, b: u64) -> CFMutableDictionaryRef;
    fn IOReportChannelGetGroup(ch: CFDictionaryRef) -> CFStringRef;
    fn IOReportChannelGetUnitLabel(ch: CFDictionaryRef) -> CFStringRef;
    fn IOReportSimpleGetIntegerValue(ch: CFDictionaryRef, i: i32) -> i64;
}

const SUB_CPU: &str = "CPU Complex Performance States";
const SUB_GPU: &str = "GPU Performance States";
const SUB_AMC: &str = "Perf Counters";

/// One channel's change since the previous sample: residency per state, or a counter's delta.
struct Chan {
    sub: String,
    name: String,
    states: Vec<State>,
    simple: Option<i64>,
}

/// A subscription to the CPU cluster and GPU performance-state channels.
struct Report {
    sub: Cf,
    chans: Cf,
    prev: Option<Cf>,
    prev_at: Option<std::time::Instant>,
}

impl Report {
    fn new() -> Option<Report> {
        let pairs = [("CPU Stats", SUB_CPU), ("GPU Stats", SUB_GPU), ("AMC Stats", SUB_AMC)];
        let mut all: Option<Cf> = None;
        for (g, s) in pairs {
            let (g, s) = (Cf::string(g), Cf::string(s));
            let Some(c) = Cf::new(unsafe { IOReportCopyChannelsInGroup(g.0, s.0, 0, 0, 0) }) else { continue };
            match &all {
                None => all = Some(c),
                Some(a) => unsafe { IOReportMergeChannels(a.0 as CFMutableDictionaryRef, c.0 as CFMutableDictionaryRef, ptr::null()) },
            }
        }
        let all = all?;
        let mut subbed: CFMutableDictionaryRef = ptr::null_mut();
        let sub = Cf::new(unsafe { IOReportCreateSubscription(ptr::null(), all.0 as CFMutableDictionaryRef, &mut subbed, 0, ptr::null()) })?;
        let chans = Cf::new(subbed)?;
        Some(Report { sub, chans, prev: None, prev_at: None })
    }

    /// Each channel's change since the previous call, and the seconds between; empty on the first.
    fn sample(&mut self) -> (Vec<Chan>, f64) {
        let Some(now) = Cf::new(unsafe { IOReportCreateSamples(self.sub.0, self.chans.0 as CFMutableDictionaryRef, ptr::null()) }) else { return (Vec::new(), 0.0) };
        let at = std::time::Instant::now();
        let secs = self.prev_at.replace(at).map(|p| at.duration_since(p).as_secs_f64()).unwrap_or(0.0);
        let Some(prev) = self.prev.replace(now) else { return (Vec::new(), 0.0) };
        let now = self.prev.as_ref().expect("just set");
        let Some(delta) = Cf::new(unsafe { IOReportCreateSamplesDelta(prev.0, now.0, ptr::null()) }) else { return (Vec::new(), 0.0) };
        let key = Cf::string("IOReportChannels");
        let arr = unsafe { CFDictionaryGetValue(delta.0, key.0) };
        if arr.is_null() {
            return (Vec::new(), 0.0);
        }
        let mut out = Vec::new();
        for i in 0..unsafe { CFArrayGetCount(arr) } {
            let ch = unsafe { CFArrayGetValueAtIndex(arr, i) };
            let (Some(sub), Some(name)) = (cf_str(unsafe { IOReportChannelGetSubGroup(ch) }), cf_str(unsafe { IOReportChannelGetChannelName(ch) })) else { continue };
            // Format 1 = a simple counter; 2 = state residencies.
            if unsafe { IOReportChannelGetFormat(ch) } == 1 {
                out.push(Chan { sub, name, states: Vec::new(), simple: Some(unsafe { IOReportSimpleGetIntegerValue(ch, 0) }) });
                continue;
            }
            let n = unsafe { IOReportStateGetCount(ch) };
            let states = (0..n)
                .filter_map(|k| Some(State { name: cf_str(unsafe { IOReportStateGetNameForIndex(ch, k) })?, ticks: unsafe { IOReportStateGetResidency(ch, k) } }))
                .collect();
            out.push(Chan { sub, name, states, simple: None });
        }
        (out, secs)
    }
}

/// Adds `b`'s residencies into `a`, state by state (for SoCs with several clusters of a kind).
fn merge(a: &mut Vec<State>, b: Vec<State>) {
    if a.is_empty() {
        *a = b;
        return;
    }
    for (x, y) in a.iter_mut().zip(b) {
        if x.name == y.name {
            x.ticks += y.ticks;
        }
    }
}

// ---------------------------------------------------------------- Host

fn sysctl_bytes(name: &str) -> io::Result<Vec<u8>> {
    let c = CString::new(name).map_err(io::Error::other)?;
    let mut len = 0usize;
    if unsafe { sysctlbyname(c.as_ptr(), ptr::null_mut(), &mut len, ptr::null(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0u8; len];
    if unsafe { sysctlbyname(c.as_ptr(), buf.as_mut_ptr() as *mut c_void, &mut len, ptr::null(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    buf.truncate(len);
    Ok(buf)
}

fn sysctl_u64(name: &str) -> io::Result<u64> {
    let b = sysctl_bytes(name)?;
    match b.len() {
        4 => Ok(u32::from_ne_bytes(b[..4].try_into().unwrap()) as u64),
        8 => Ok(u64::from_ne_bytes(b[..8].try_into().unwrap())),
        n => Err(io::Error::other(format!("{name}: unexpected size {n}"))),
    }
}

fn sysctl_string(name: &str) -> io::Result<String> {
    let b = sysctl_bytes(name)?;
    Ok(String::from_utf8_lossy(&b).trim_end_matches('\0').to_string())
}

/// `struct vm_statistics64` (mach/vm_statistics.h).
#[repr(C)]
#[derive(Default)]
struct VmStatistics64 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

const HOST_VM_INFO64: i32 = 4;
const PROCESSOR_CPU_LOAD_INFO: i32 = 2;

/// The `pmgr` DVFS tables, read once.
struct Tables {
    e: Vec<f64>,
    p: Vec<f64>,
    gpu: Vec<f64>,
}

impl Tables {
    fn read() -> Tables {
        let pmgr = registry_path("IODeviceTree:/arm-io/pmgr");
        let t = |name: &str| pmgr.as_ref().and_then(|p| property(p, name)).and_then(|d| cf_data(d.0)).map(|b| dvfs::table_mhz(&b)).unwrap_or_default();
        Tables { e: t(dvfs::TABLE_E), p: t(dvfs::TABLE_P), gpu: t(dvfs::TABLE_GPU) }
    }
}

/// Mach, sysctl, IORegistry and IOReport.
pub struct RealHost {
    host: mach_port_t,
    report: Option<Report>,
    tables: Option<Tables>,
}

// CF objects here are only touched by the thread that owns the backend at a time.
unsafe impl Send for RealHost {}

impl RealHost {
    pub fn new() -> RealHost {
        RealHost { host: unsafe { mach_host_self() }, report: None, tables: None }
    }

    fn tables(&mut self) -> &Tables {
        self.tables.get_or_insert_with(Tables::read)
    }
}

impl Default for RealHost {
    fn default() -> RealHost {
        RealHost::new()
    }
}

impl Drop for RealHost {
    fn drop(&mut self) {
        unsafe { mach_port_deallocate(mach_task_self_, self.host) };
    }
}

impl Host for RealHost {
    /// `hw.perflevelN`: N = 0 is Performance, 1 Efficiency on the j493 (macOS numbers the E
    /// cores 0–3 in IODeviceTree `cpus`, `cluster-type` "E"; checked 2026-12-05).
    fn perf_levels(&mut self) -> io::Result<Vec<PerfLevel>> {
        let n = sysctl_u64("hw.nperflevels")?;
        (0..n)
            .map(|i| {
                let name = sysctl_string(&format!("hw.perflevel{i}.name"))?;
                let cpus = sysctl_u64(&format!("hw.perflevel{i}.logicalcpu"))? as usize;
                let core_type = if name.eq_ignore_ascii_case("Efficiency") { CoreType::Efficiency } else { CoreType::Performance };
                Ok(PerfLevel { core_type, cpus })
            })
            .collect()
    }

    fn cpu_ticks(&mut self) -> io::Result<Vec<CpuTicks>> {
        let mut ncpu = 0u32;
        let mut info: *mut i32 = ptr::null_mut();
        let mut count = 0u32;
        let kr = unsafe { host_processor_info(self.host, PROCESSOR_CPU_LOAD_INFO, &mut ncpu, &mut info, &mut count) };
        if kr != 0 {
            return Err(kerr("host_processor_info", kr));
        }
        let v = unsafe { std::slice::from_raw_parts(info, count as usize) };
        // CPU_STATE_USER, SYSTEM, IDLE, NICE; the counters are unsigned 32-bit.
        let ticks = v.chunks_exact(4).take(ncpu as usize).map(|c| CpuTicks { user: c[0] as u32 as u64, system: c[1] as u32 as u64, idle: c[2] as u32 as u64, nice: c[3] as u32 as u64 }).collect();
        unsafe { vm_deallocate(mach_task_self_, info as usize, count as usize * std::mem::size_of::<i32>()) };
        Ok(ticks)
    }

    fn vm_pages(&mut self) -> io::Result<VmPages> {
        let mut s = VmStatistics64::default();
        let mut count = (std::mem::size_of::<VmStatistics64>() / std::mem::size_of::<i32>()) as u32;
        let kr = unsafe { host_statistics64(self.host, HOST_VM_INFO64, &mut s as *mut VmStatistics64 as *mut i32, &mut count) };
        if kr != 0 {
            return Err(kerr("host_statistics64", kr));
        }
        let mut page = 0usize;
        let kr = unsafe { host_page_size(self.host, &mut page) };
        if kr != 0 {
            return Err(kerr("host_page_size", kr));
        }
        Ok(VmPages {
            page_size: page as u64,
            total_bytes: sysctl_u64("hw.memsize")?,
            free: s.free_count as u64,
            inactive: s.inactive_count as u64,
            speculative: s.speculative_count as u64,
            purgeable: s.purgeable_count as u64,
        })
    }

    /// `struct xsw_usage { u64 total, avail, used; u32 pagesize; bool encrypted }`.
    fn swap_used(&mut self) -> io::Result<u64> {
        let b = sysctl_bytes("vm.swapusage")?;
        if b.len() < 24 {
            return Err(io::Error::other("vm.swapusage: short"));
        }
        Ok(u64::from_ne_bytes(b[16..24].try_into().unwrap()))
    }

    /// `AppleSmartBattery`: Voltage (mV), Amperage (mA, + charging), and Temperature (0.01 °C),
    /// which macOS 27.3 keeps only in `AppleSmartBatteryPack`'s `BatteryData` dictionary.
    /// Current and power are magnitudes, as on Fedora.
    fn battery(&mut self) -> io::Result<Option<Battery>> {
        let Some(b) = service("AppleSmartBattery") else { return Ok(None) };
        let get = |k: &str| search_property(&b, k).and_then(|v| cf_i64(v.0));
        let (Some(mv), Some(ma)) = (get("Voltage"), get("Amperage")) else { return Ok(None) };
        let voltage = mv as f64 / 1000.0;
        let current = (ma as f64 / 1000.0).abs();
        let in_pack_data = || {
            let pack = service("AppleSmartBatteryPack")?;
            let data = property(&pack, "BatteryData")?;
            let k = Cf::string("Temperature");
            cf_i64(unsafe { CFDictionaryGetValue(data.0, k.0) })
        };
        let temp = get("Temperature").or_else(in_pack_data).map(|t| t as f64 / 100.0).unwrap_or(f64::NAN);
        Ok(Some(Battery { voltage, current, power: voltage * current, temp }))
    }

    fn clocks(&mut self) -> io::Result<Clocks> {
        let (e_max, p_max) = {
            let t = self.tables();
            (dvfs::max_mhz(&t.e), dvfs::max_mhz(&t.p))
        };
        let mut c = Clocks::default();
        c.cluster_max_mhz.extend(e_max.map(|m| (CoreType::Efficiency, m)));
        c.cluster_max_mhz.extend(p_max.map(|m| (CoreType::Performance, m)));
        if self.report.is_none() {
            self.report = Report::new();
        }
        let Some(report) = self.report.as_mut() else { return Ok(c) };
        let (mut e, mut p, mut g) = (Vec::new(), Vec::new(), Vec::new());
        let (mut ane, mut dram): (Option<i64>, Option<i64>) = (None, None);
        let (chans, secs) = report.sample();
        for Chan { sub, name, states, simple } in chans {
            match sub.as_str() {
                // ECPU/PCPU (ECPM/PCPM are the cluster memory ports, not the cores).
                SUB_CPU if name.starts_with("ECPU") => merge(&mut e, states),
                SUB_CPU if name.starts_with("PCPU") => merge(&mut p, states),
                SUB_GPU if name == "GPUPH" => merge(&mut g, states),
                SUB_AMC if name == "ANE RD" || name == "ANE WR" => *ane.get_or_insert(0) += simple.unwrap_or(0),
                SUB_AMC if name == "DCS RD" || name == "DCS WR" => *dram.get_or_insert(0) += simple.unwrap_or(0),
                _ => {}
            }
        }
        let rate = |b: Option<i64>| b.filter(|_| secs > 0.0).map(|b| b.max(0) as f64 / secs);
        (c.ane_bytes_per_s, c.dram_bytes_per_s) = (rate(ane), rate(dram));
        let t = self.tables.as_ref().expect("read above");
        if let Some(m) = dvfs::cluster_mhz(&e, &t.e) {
            c.cluster_mhz.push((CoreType::Efficiency, m));
        }
        if let Some(m) = dvfs::cluster_mhz(&p, &t.p) {
            c.cluster_mhz.push((CoreType::Performance, m));
        }
        (c.gpu_mhz, c.gpu_busy) = dvfs::gpu(&g, &t.gpu);
        Ok(c)
    }

    /// The root's `compatible` strings, then its `platform-name` ("t8112"). `arm-io`'s
    /// `compatible` is "arm-io,t8110" on the M2 under macOS 27, which would misname the SoC.
    fn compatible(&mut self) -> io::Result<Vec<String>> {
        let root = registry_path("IODeviceTree:/").ok_or_else(|| io::Error::other("no IODeviceTree root"))?;
        let strings = |k: &str| -> Vec<String> {
            property(&root, k)
                .and_then(|d| cf_data(d.0))
                .map(|b| b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
                .unwrap_or_default()
        };
        let mut v = strings("compatible");
        v.extend(strings("platform-name"));
        if v.is_empty() {
            return Err(io::Error::other("IODeviceTree root has no compatible"));
        }
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    //! Against this Mac: plausible ranges only.
    use super::*;

    #[test]
    fn smc_key_count_and_attributes() {
        let mut s = RealSmc::open().expect("AppleSMC opens without root");
        let n = s.key_count().unwrap();
        assert!(n > 1000, "#KEY = {n}");
        let tp = s.key_info(*b"F0Ac").unwrap();
        assert_eq!((&tp.ty, tp.size), (b"flt ", 4));
        assert_ne!(tp.attr & ATTR_READ, 0, "F0Ac attr {:#x}", tp.attr);
        assert_eq!(tp.attr & ATTR_FUNCTION, 0, "F0Ac attr {:#x}", tp.attr);
        assert!(s.key_info(*b"zzzz").is_err());
        let k0 = s.key_at(0).unwrap();
        assert!(k0.iter().all(|c| c.is_ascii_graphic() || *c == b' '), "{k0:?}");
    }

    #[test]
    fn cpu_ticks_and_levels() {
        let mut h = RealHost::new();
        let l = h.perf_levels().unwrap();
        let cpus: usize = l.iter().map(|x| x.cpus).sum();
        assert!(l.iter().any(|x| x.core_type == CoreType::Efficiency));
        let t = h.cpu_ticks().unwrap();
        assert_eq!(t.len(), cpus);
        assert!(t.iter().all(|c| c.idle > 0));
    }

    #[test]
    fn memory_and_swap() {
        let mut h = RealHost::new();
        let p = h.vm_pages().unwrap();
        assert!(p.total_bytes >= 4 << 30);
        assert!(p.page_size == 16384 || p.page_size == 4096);
        assert!(crate::mem::available_bytes(&p) < p.total_bytes);
        assert!(h.swap_used().is_ok());
    }

    /// `SF_GREP=ane cargo test -p siliconfan-backend-macos dump_all_channels -- --ignored --nocapture`:
    /// every IOReport channel whose group, subgroup or name contains SF_GREP, with its 3 s delta.
    #[test]
    #[ignore]
    fn dump_all_channels() {
        let grep = std::env::var("SF_GREP").unwrap_or_default().to_lowercase();
        let c = Cf::new(unsafe { IOReportCopyAllChannels(0, 0) }).expect("channels");
        let mut subbed: CFMutableDictionaryRef = ptr::null_mut();
        let sub = Cf::new(unsafe { IOReportCreateSubscription(ptr::null(), c.0 as CFMutableDictionaryRef, &mut subbed, 0, ptr::null()) }).unwrap();
        let chans = Cf::new(subbed).unwrap();
        let a = Cf::new(unsafe { IOReportCreateSamples(sub.0, chans.0 as CFMutableDictionaryRef, ptr::null()) }).unwrap();
        let secs = std::env::var("SF_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
        std::thread::sleep(std::time::Duration::from_secs(secs));
        let b = Cf::new(unsafe { IOReportCreateSamples(sub.0, chans.0 as CFMutableDictionaryRef, ptr::null()) }).unwrap();
        let d = Cf::new(unsafe { IOReportCreateSamplesDelta(a.0, b.0, ptr::null()) }).unwrap();
        let key = Cf::string("IOReportChannels");
        let arr = unsafe { CFDictionaryGetValue(d.0, key.0) };
        for i in 0..unsafe { CFArrayGetCount(arr) } {
            let ch = unsafe { CFArrayGetValueAtIndex(arr, i) };
            let g = cf_str(unsafe { IOReportChannelGetGroup(ch) }).unwrap_or_default();
            let sg = cf_str(unsafe { IOReportChannelGetSubGroup(ch) }).unwrap_or_default();
            let name = cf_str(unsafe { IOReportChannelGetChannelName(ch) }).unwrap_or_default();
            if !format!("{g}|{sg}|{name}").to_lowercase().contains(&grep) {
                continue;
            }
            let fmt = unsafe { IOReportChannelGetFormat(ch) };
            let v = match fmt {
                1 => format!("{} {}", unsafe { IOReportSimpleGetIntegerValue(ch, 0) }, cf_str(unsafe { IOReportChannelGetUnitLabel(ch) }).unwrap_or_default()),
                2 => (0..unsafe { IOReportStateGetCount(ch) })
                    .map(|k| format!("{}={}", cf_str(unsafe { IOReportStateGetNameForIndex(ch, k) }).unwrap_or_default(), unsafe { IOReportStateGetResidency(ch, k) }))
                    .collect::<Vec<_>>()
                    .join(" "),
                f => format!("fmt {f}"),
            };
            println!("{g} | {sg} | {name} | {v}");
        }
    }

    /// Plan R research aid, every channel of the IOReport group "AMC Stats":
    /// `cargo test -p siliconfan-backend-macos dump_amc_stats -- --ignored --nocapture`
    /// prints `group | subgroup | channel | unit | format` (format: 1 simple, 2 state,
    /// 3 histogram, 4 simple array). With `SF_CSV=path` it also writes `SF_SAMPLES` (default 30)
    /// 1 s deltas: `time` (seconds since start), then one column per channel (simple ones only),
    /// headed `subgroup/channel`.
    #[test]
    #[ignore]
    fn dump_amc_stats() {
        use std::io::Write;
        let g = Cf::string("AMC Stats");
        let c = Cf::new(unsafe { IOReportCopyChannelsInGroup(g.0, ptr::null(), 0, 0, 0) }).expect("AMC Stats");
        let mut subbed: CFMutableDictionaryRef = ptr::null_mut();
        let sub = Cf::new(unsafe { IOReportCreateSubscription(ptr::null(), c.0 as CFMutableDictionaryRef, &mut subbed, 0, ptr::null()) }).unwrap();
        let chans = Cf::new(subbed).unwrap();
        let sample = || Cf::new(unsafe { IOReportCreateSamples(sub.0, chans.0 as CFMutableDictionaryRef, ptr::null()) }).unwrap();
        let key = Cf::string("IOReportChannels");
        // (header, value) per simple channel of one 1 s delta, in IOReport's order.
        let delta = |a: &Cf, b: &Cf, list: bool| -> Vec<(String, i64)> {
            let d = Cf::new(unsafe { IOReportCreateSamplesDelta(a.0, b.0, ptr::null()) }).unwrap();
            let arr = unsafe { CFDictionaryGetValue(d.0, key.0) };
            let mut out = Vec::new();
            for i in 0..unsafe { CFArrayGetCount(arr) } {
                let ch = unsafe { CFArrayGetValueAtIndex(arr, i) };
                let gr = cf_str(unsafe { IOReportChannelGetGroup(ch) }).unwrap_or_default();
                let sg = cf_str(unsafe { IOReportChannelGetSubGroup(ch) }).unwrap_or_default();
                let name = cf_str(unsafe { IOReportChannelGetChannelName(ch) }).unwrap_or_default();
                let unit = cf_str(unsafe { IOReportChannelGetUnitLabel(ch) }).unwrap_or_default();
                let fmt = unsafe { IOReportChannelGetFormat(ch) };
                if list {
                    println!("{gr} | {sg} | {name} | {unit} | {fmt}");
                }
                if fmt == 1 {
                    out.push((format!("{sg}/{name}"), unsafe { IOReportSimpleGetIntegerValue(ch, 0) }));
                }
            }
            out
        };
        let mut a = sample();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let mut b = sample();
        println!("group | subgroup | channel | unit | format");
        let first = delta(&a, &b, true);
        let Ok(path) = std::env::var("SF_CSV") else { return };
        let n: usize = std::env::var("SF_SAMPLES").ok().and_then(|s| s.parse().ok()).unwrap_or(30);
        let mut f = std::fs::File::create(&path).expect("SF_CSV");
        let head: Vec<String> = first.iter().map(|(h, _)| format!("\"{h}\"")).collect();
        writeln!(f, "time,{}", head.join(",")).unwrap();
        let t0 = std::time::Instant::now();
        let mut row = first;
        for k in 0..n {
            let vals: Vec<String> = row.iter().map(|(_, v)| v.to_string()).collect();
            writeln!(f, "{:.3},{}", t0.elapsed().as_secs_f64(), vals.join(",")).unwrap();
            if k + 1 == n {
                break;
            }
            a = b;
            std::thread::sleep(std::time::Duration::from_secs(1));
            b = sample();
            row = delta(&a, &b, false);
            assert_eq!(row.len(), head.len(), "channel set changed");
        }
    }

    /// `cargo test -p siliconfan-backend-macos dump_energy_model -- --ignored --nocapture`:
    /// the "Energy Model" channels (names, units, 1 s deltas), a measurement aid.
    #[test]
    #[ignore]
    fn dump_energy_model() {
        let g = Cf::string("Energy Model");
        let c = Cf::new(unsafe { IOReportCopyChannelsInGroup(g.0, ptr::null(), 0, 0, 0) }).expect("Energy Model");
        let mut subbed: CFMutableDictionaryRef = ptr::null_mut();
        let sub = Cf::new(unsafe { IOReportCreateSubscription(ptr::null(), c.0 as CFMutableDictionaryRef, &mut subbed, 0, ptr::null()) }).unwrap();
        let chans = Cf::new(subbed).unwrap();
        let a = Cf::new(unsafe { IOReportCreateSamples(sub.0, chans.0 as CFMutableDictionaryRef, ptr::null()) }).unwrap();
        let secs = std::env::var("SF_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        std::thread::sleep(std::time::Duration::from_secs(secs));
        let b = Cf::new(unsafe { IOReportCreateSamples(sub.0, chans.0 as CFMutableDictionaryRef, ptr::null()) }).unwrap();
        let d = Cf::new(unsafe { IOReportCreateSamplesDelta(a.0, b.0, ptr::null()) }).unwrap();
        let key = Cf::string("IOReportChannels");
        let arr = unsafe { CFDictionaryGetValue(d.0, key.0) };
        for i in 0..unsafe { CFArrayGetCount(arr) } {
            let ch = unsafe { CFArrayGetValueAtIndex(arr, i) };
            let name = cf_str(unsafe { IOReportChannelGetChannelName(ch) }).unwrap_or_default();
            let unit = cf_str(unsafe { IOReportChannelGetUnitLabel(ch) }).unwrap_or_default();
            let fmt = unsafe { IOReportChannelGetFormat(ch) };
            let v = if fmt == 1 { unsafe { IOReportSimpleGetIntegerValue(ch, 0) } } else { -1 };
            println!("{name:28} fmt {fmt} unit {unit:4} {v}");
        }
    }

    /// `cargo test -p siliconfan-backend-macos dump_ioreport_states -- --ignored --nocapture`:
    /// the real state names and 1 s tick deltas, next to the DVFS tables (a measurement aid).
    #[test]
    #[ignore]
    fn dump_ioreport_states() {
        let mut r = Report::new().expect("IOReport");
        r.sample();
        std::thread::sleep(std::time::Duration::from_secs(1));
        for Chan { sub, name, states, .. } in r.sample().0 {
            if name.starts_with("ECPU") || name.starts_with("PCPU") || name == "GPUPH" {
                let v: Vec<String> = states.iter().map(|s| format!("{}={}", s.name, s.ticks)).collect();
                println!("{sub} / {name} ({}): {}", states.len(), v.join(" "));
            }
        }
        let mut h = RealHost::new();
        let _ = h.clocks();
        println!("tables: {:?}", h.tables.as_ref().map(|t| (t.e.len(), t.p.len(), t.gpu.len())));
    }

    /// The Neural Engine's traffic is a rate from the second sample on (idle: about 0).
    #[test]
    fn ane_traffic_from_ioreport() {
        let mut h = RealHost::new();
        assert_eq!(h.clocks().unwrap().ane_bytes_per_s, None);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let c = h.clocks().unwrap();
        let v = c.ane_bytes_per_s.expect("ANE RD/WR channels");
        assert!((0.0..100e9).contains(&v), "{v}");
        // Something always reads DRAM (at least the display), never past the M2's 100 GB/s.
        let d = c.dram_bytes_per_s.expect("DCS RD/WR channels");
        assert!((1e6..100e9).contains(&d), "{d}");
    }

    #[test]
    fn clocks_from_ioreport() {
        let mut h = RealHost::new();
        let first = h.clocks().unwrap();
        let emax = first.cluster_max_mhz.iter().find(|x| x.0 == CoreType::Efficiency).unwrap().1;
        assert!((2000.0..=2500.0).contains(&emax), "E max {emax}");
        std::thread::sleep(std::time::Duration::from_millis(300));
        let c = h.clocks().unwrap();
        assert_eq!(c.cluster_mhz.len(), 2, "{c:?}");
        for (_, m) in &c.cluster_mhz {
            assert!((500.0..=3600.0).contains(m), "{c:?}");
        }
        let busy = c.gpu_busy.expect("GPU busy");
        assert!((0.0..=100.0).contains(&busy));
    }

    #[test]
    fn battery_values() {
        let Some(b) = RealHost::new().battery().unwrap() else { return };
        assert!((9.0..=14.0).contains(&b.voltage), "{b:?}");
        assert!((5.0..=60.0).contains(&b.temp), "{b:?}");
        assert!(b.current >= 0.0 && (b.power - b.voltage * b.current).abs() < 1e-9);
    }

    #[test]
    fn soc_and_board() {
        let c = RealHost::new().compatible().unwrap();
        let (board, soc) = crate::board::board_and_soc(&c);
        assert!(board.is_some() && soc.is_some(), "{c:?}");
    }
}
