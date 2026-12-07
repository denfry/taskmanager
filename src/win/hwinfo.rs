//! What the machine is, as Windows' Task Manager shows it beside the charts: the processor's name, speed, cores and
//! caches; the memory's speed, slots and form factor; the graphics adapters; the network connection. It doesn't
//! change while the machine runs, so it is read once, on a thread of its own, without administrator rights.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
    GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetPhysicallyInstalledSystemMemory, GetSystemFirmwareTable, RSMB, RelationAll,
    RelationCache, RelationProcessorCore, RelationProcessorPackage, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hardware {
    pub cpu: Cpu,
    pub memory: Memory,
    pub gpus: Vec<Gpu>,
    pub network: Option<Network>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cpu {
    pub name: Option<String>,
    pub base_mhz: Option<u32>,
    pub sockets: u32,
    pub cores: u32,
    pub logical: u32,
    /// Bytes of L1, L2 and L3 cache, every core's added up, as Task Manager counts them.
    pub caches: [u64; 3],
    /// Hardware virtualization is switched on in the firmware.
    pub virtualization: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    /// Installed, bytes (what the modules hold, not what Windows can use).
    pub installed: Option<u64>,
    /// MT/s the modules run at.
    pub speed: Option<u32>,
    pub slots_used: Option<u32>,
    pub slots_total: Option<u32>,
    pub form_factor: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub dedicated: u64,
    pub shared: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    /// "Ethernet", "Wi-Fi": the connection's name in Windows.
    pub name: String,
    /// The adapter ("Realtek PCIe GbE Family Controller").
    pub adapter: String,
    pub ipv4: Option<Ipv4Addr>,
    pub ipv6: Option<Ipv6Addr>,
}

pub fn read() -> Hardware {
    Hardware {
        cpu: cpu(),
        memory: memory(),
        gpus: gpus(),
        network: network(),
    }
}

fn cpu() -> Cpu {
    let key = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
    let mut c = Cpu {
        name: super::registry::hklm_string(key, "ProcessorNameString").map(|s| s.trim().to_string()),
        base_mhz: super::registry::hklm_dword(key, "~MHz"),
        logical: unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) },
        virtualization: unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) }.as_bool(),
        ..Cpu::default()
    };
    let mut len = 0u32;
    let _ = unsafe { GetLogicalProcessorInformationEx(RelationAll, None, &mut len) };
    if len == 0 {
        return c;
    }
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    if unsafe { GetLogicalProcessorInformationEx(RelationAll, Some(buf.as_mut_ptr().cast()), &mut len) }.is_err() {
        return c;
    }
    let bytes = len as usize;
    let mut offset = 0usize;
    // records of their own size each; every one is checked to lie inside what Windows wrote
    while offset + size_of::<u32>() * 2 <= bytes {
        let rec = unsafe { &*(buf.as_ptr().cast::<u8>().add(offset).cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>()) };
        let size = rec.Size as usize;
        if size == 0 || offset + size > bytes {
            break;
        }
        match rec.Relationship {
            r if r == RelationProcessorCore => c.cores += 1,
            r if r == RelationProcessorPackage => c.sockets += 1,
            r if r == RelationCache => {
                let cache = unsafe { rec.Anonymous.Cache };
                if (1..=3).contains(&cache.Level) {
                    c.caches[cache.Level as usize - 1] += cache.CacheSize as u64;
                }
            }
            _ => {}
        }
        offset += size;
    }
    c
}

fn memory() -> Memory {
    let mut kb = 0u64;
    let installed = unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) }.ok().map(|_| kb * 1024);
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    let mut m = Memory {
        installed,
        ..Memory::default()
    };
    if size == 0 {
        return m;
    }
    let mut buf = vec![0u8; size as usize];
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) } as usize;
    // RawSMBIOSData: 8 bytes of header, then the structures
    if got > 8 {
        let table = parse_memory_devices(&buf[8..got.min(buf.len())]);
        m.speed = table.speed;
        m.slots_used = Some(table.used);
        m.slots_total = table.total.or(Some(table.devices)).filter(|&t| t > 0);
        m.form_factor = table.form_factor;
    }
    m
}

#[derive(Debug, Default, PartialEq)]
struct MemoryTable {
    devices: u32,
    used: u32,
    total: Option<u32>,
    speed: Option<u32>,
    form_factor: Option<&'static str>,
}

/// SMBIOS type 16 (the memory array: how many slots) and type 17 (each slot: what is in it). Every read is
/// bounds-checked: a firmware table is whatever the board's maker wrote.
fn parse_memory_devices(data: &[u8]) -> MemoryTable {
    let u16_at = |s: &[u8], at: usize| s.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let mut t = MemoryTable::default();
    let mut i = 0usize;
    while i + 4 <= data.len() {
        let (kind, len) = (data[i], data[i + 1] as usize);
        if len < 4 || i + len > data.len() {
            break;
        }
        let s = &data[i..i + len];
        match kind {
            // physical memory array used as system memory (Use = 3)
            16 if s.get(5) == Some(&3) => {
                if let Some(n) = u16_at(s, 0x0D) {
                    *t.total.get_or_insert(0) += n as u32;
                }
            }
            17 => {
                t.devices += 1;
                let size = u16_at(s, 0x0C).unwrap_or(0);
                if size != 0 && size != 0xFFFF {
                    t.used += 1;
                    t.form_factor = t.form_factor.or(match s.get(0x0E) {
                        Some(0x09) => Some("DIMM"),
                        Some(0x0D) => Some("SODIMM"),
                        Some(0x0B) => Some("Row of chips"),
                        _ => None,
                    });
                    // the configured speed (what the modules run at), else their rated one
                    let speed = u16_at(s, 0x20).filter(|&v| v != 0 && v != 0xFFFF).or(u16_at(s, 0x15));
                    if let Some(v) = speed.filter(|&v| v != 0 && v != 0xFFFF) {
                        t.speed = Some(t.speed.map_or(v as u32, |cur: u32| cur.min(v as u32)));
                    }
                }
            }
            127 => break, // end of table
            _ => {}
        }
        // the formatted part is followed by its strings, ended by two zero bytes
        let mut j = i + len;
        while j + 1 < data.len() && !(data[j] == 0 && data[j + 1] == 0) {
            j += 1;
        }
        i = j + 2;
    }
    t
}

fn gpus() -> Vec<Gpu> {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    let mut out: Vec<Gpu> = Vec::new();
    for i in 0.. {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(i) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        // the Basic Render Driver is software, not a graphics card
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..end]).trim().to_string();
        // one card is listed once per output it drives
        if !out.iter().any(|g| g.name == name) {
            out.push(Gpu {
                name,
                dedicated: desc.DedicatedVideoMemory as u64,
                shared: desc.SharedSystemMemory as u64,
            });
        }
    }
    out
}

/// The connection the machine reaches the network through: an adapter that is up and has a gateway, a wired or
/// wireless one before a tunnel (a VPN's adapter also has a gateway, but it is not the machine's own connection).
fn network() -> Option<Network> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut len = 16 * 1024u32;
    let mut buf: Vec<u64>;
    loop {
        buf = vec![0u64; (len as usize).div_ceil(8)];
        let r = unsafe {
            GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr().cast()), &mut len)
        };
        match r {
            0 => break,
            111 => continue, // ERROR_BUFFER_OVERFLOW: `len` now says how much
            _ => return None,
        }
    }
    // IF_TYPE_ETHERNET_CSMACD and IF_TYPE_IEEE80211
    const PHYSICAL: [u32; 2] = [6, 71];
    let mut best: Option<(bool, Network)> = None;
    let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !cur.is_null() {
        let a = unsafe { &*cur };
        cur = a.Next;
        if a.OperStatus != IfOperStatusUp || a.FirstGatewayAddress.is_null() {
            continue;
        }
        let physical = PHYSICAL.contains(&a.IfType);
        if best.as_ref().is_some_and(|(p, _)| *p || !physical) {
            continue;
        }
        let mut net = Network {
            name: unsafe { a.FriendlyName.to_string() }.unwrap_or_default(),
            adapter: unsafe { a.Description.to_string() }.unwrap_or_default(),
            ..Network::default()
        };
        let mut addr = a.FirstUnicastAddress;
        while !addr.is_null() {
            let u = unsafe { &*addr };
            addr = u.Next;
            match ip_of(u.Address.lpSockaddr) {
                Some(IpAddr::V4(v4)) => net.ipv4 = net.ipv4.or(Some(v4)),
                // a link-local address (fe80::) is not the one Task Manager shows when there is another
                Some(IpAddr::V6(v6)) if net.ipv6.is_none_or(|cur| cur.is_unicast_link_local()) => net.ipv6 = Some(v6),
                _ => {}
            }
        }
        best = Some((physical, net));
    }
    best.map(|(_, n)| n)
}

fn ip_of(sa: *const SOCKADDR) -> Option<IpAddr> {
    if sa.is_null() {
        return None;
    }
    unsafe {
        match (*sa).sa_family {
            f if f == AF_INET => {
                let v4 = &*sa.cast::<SOCKADDR_IN>();
                Some(IpAddr::V4(Ipv4Addr::from(u32::from_be(v4.sin_addr.S_un.S_addr))))
            }
            f if f == AF_INET6 => {
                let v6 = &*sa.cast::<SOCKADDR_IN6>();
                Some(IpAddr::V6(Ipv6Addr::from(v6.sin6_addr.u.Byte)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_machine_is_described() {
        let h = read();
        assert!(h.cpu.name.as_deref().is_some_and(|n| !n.is_empty()));
        assert!(h.cpu.cores >= 1 && h.cpu.logical >= h.cpu.cores && h.cpu.sockets >= 1);
        assert!(h.cpu.caches[1] > 0, "an L2 cache");
        assert!(h.memory.installed.is_some_and(|b| b > 1 << 30));
    }

    /// A type 16 array with 4 slots, one filled SODIMM slot at 3200 MT/s configured, one empty slot, end of table.
    #[test]
    fn memory_slots_speed_and_form_factor() {
        let mut t = Vec::new();
        // type 16, length 0x17: Use (offset 5) = 3, number of devices (0x0D) = 4
        let mut a = vec![16u8, 0x17, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0];
        a.extend_from_slice(&4u16.to_le_bytes());
        a.resize(0x17, 0);
        t.extend(&a);
        t.extend([0, 0]);
        let slot = |size: u16| {
            let mut s = vec![0u8; 0x22];
            s[0] = 17;
            s[1] = 0x22;
            s[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
            s[0x0E] = 0x0D;
            s[0x15..0x17].copy_from_slice(&3600u16.to_le_bytes());
            s[0x20..0x22].copy_from_slice(&3200u16.to_le_bytes());
            s
        };
        t.extend(slot(8192));
        t.extend(b"BANK 0\0\0");
        t.extend(slot(0));
        t.extend([0, 0]);
        t.extend([127, 4, 0, 0, 0, 0]);
        let m = parse_memory_devices(&t);
        assert_eq!(
            m,
            MemoryTable {
                devices: 2,
                used: 1,
                total: Some(4),
                speed: Some(3200),
                form_factor: Some("SODIMM"),
            }
        );
        assert_eq!(parse_memory_devices(&[17, 200, 0]), MemoryTable::default());
    }
}

#[cfg(test)]
mod diag {
    #[test]
    #[ignore = "diagnostic: prints this machine"]
    fn print() {
        println!("{:#?}", super::read());
    }
}
