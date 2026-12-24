//! 本机局域网地址探测。

use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};

/// 取本机内网出口 IPv4，供登录记录与后续局域网互传定位使用。
///
/// 通过 UDP connect 让系统选出默认路由对应的网卡（不会真正发包），
/// 多网卡时因此优先取有默认网关、可实际通信的那块；失败时回退到主机名解析。
pub fn local_ipv4() -> String {
    for target in ["223.5.5.5:80", "8.8.8.8:80", "1.1.1.1:80"] {
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    if let IpAddr::V4(v4) = addr.ip() {
                        if usable(v4) {
                            return v4.to_string();
                        }
                    }
                }
            }
        }
    }

    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    if !host.is_empty() {
        if let Ok(addrs) = (host.as_str(), 0u16).to_socket_addrs() {
            for addr in addrs {
                if let IpAddr::V4(v4) = addr.ip() {
                    if usable(v4) {
                        return v4.to_string();
                    }
                }
            }
        }
    }

    "127.0.0.1".to_string()
}

/// 过滤回环、未指定与链路本地地址。
fn usable(ip: Ipv4Addr) -> bool {
    !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local()
}

/// 本机每块 IPv4 网卡的地址及其子网定向广播地址：`(本机地址, 子网广播地址)`。
///
/// 局域网发现不能只发 `255.255.255.255`：受限广播只有一个出接口，由路由表决定。
/// 机器上装了 VPN / 虚拟网卡（Clash TUN、WireGuard、Hyper-V、VMware 等）时，
/// 这条广播可能被送进虚拟网络，物理局域网里的其他机器就永远收不到，
/// 表现出来就是"单向可见"：对端能看见本机，本机看不见对端。
/// 因此按网卡逐个发到它自己的子网广播地址（如 192.168.30.255）。
#[cfg(windows)]
pub fn ipv4_broadcasts() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIpAddrTable, MIB_IPADDRROW_XP, MIB_IPADDRTABLE,
    };

    let mut size = 0u32;
    // 第一次调用只为问出所需缓冲区大小，固定返回 ERROR_INSUFFICIENT_BUFFER。
    unsafe { GetIpAddrTable(std::ptr::null_mut(), &mut size, 0) };
    let header = std::mem::size_of::<u32>();
    let row = std::mem::size_of::<MIB_IPADDRROW_XP>();
    if size as usize <= header {
        return Vec::new();
    }

    // 用 u32 分配，保证缓冲区按 4 字节对齐后可以安全地当成 MIB_IPADDRTABLE 使用。
    let mut buf = vec![0u32; (size as usize).div_ceil(4)];
    let table = buf.as_mut_ptr() as *mut MIB_IPADDRTABLE;
    if unsafe { GetIpAddrTable(table, &mut size, 0) } != 0 {
        return Vec::new();
    }

    let count = unsafe { (*table).dwNumEntries } as usize;
    let rows = buf.as_ptr() as *const u8;
    let mut out: Vec<(Ipv4Addr, Ipv4Addr)> = Vec::new();
    for index in 0..count {
        // table 在 Rust 里声明成 [MIB_IPADDRROW_XP; 1]，后续行只能按字节偏移读。
        let entry = unsafe {
            std::ptr::read_unaligned(rows.add(header + index * row) as *const MIB_IPADDRROW_XP)
        };
        // dwAddr / dwMask 是网络字节序的 in_addr，按内存字节还原成 Ipv4Addr。
        let ip = Ipv4Addr::from(entry.dwAddr.to_ne_bytes());
        let mask = Ipv4Addr::from(entry.dwMask.to_ne_bytes());
        let broadcast = Ipv4Addr::from(u32::from(ip) | !u32::from(mask));
        if !usable(ip) || u32::from(mask) == 0 || broadcast == ip {
            continue;
        }
        if !out.contains(&(ip, broadcast)) {
            out.push((ip, broadcast));
        }
    }
    out
}

/// 非 Windows 平台暂不做网卡枚举，由调用方回退到受限广播。
#[cfg(not(windows))]
pub fn ipv4_broadcasts() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    Vec::new()
}
