use super::*;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::fd::{FromRawFd, OwnedFd},
};

const BUILDER: &CStr = c"android/net/VpnService$Builder";
fn enabled(o: &VpnOptions, ip: IpAddr) -> bool {
    if ip.is_ipv4() {
        o.ipv4
    } else {
        o.ipv6
    }
}
pub(super) fn validate(o: &VpnOptions) -> bool {
    (o.ipv4 || o.ipv6)
        && o.mtu >= if o.ipv6 { 1280 } else { 576 }
        && (o.only_apps.is_empty() || o.except_apps.is_empty())
        && o.addresses
            .iter()
            .chain(&o.routes)
            .all(|&(ip, prefix)| enabled(o, ip) && prefix <= if ip.is_ipv4() { 32 } else { 128 })
        && [true, false].into_iter().all(|v4| {
            let active = if v4 { o.ipv4 } else { o.ipv6 };
            !active
                || o.addresses.is_empty()
                || o.addresses.iter().any(|(ip, _)| ip.is_ipv4() == v4)
        })
        && o.dns.iter().all(|ip| enabled(o, *ip))
}

impl Jni<'_, '_> {
    pub(super) fn network_dns(&self, cm: Obj) -> Result<Vec<IpAddr>> {
        let active = self.object(cm, CM, c"getActiveNetwork", c"()Landroid/net/Network;")?;
        let props = self.call(
            cm,
            CM,
            c"getLinkProperties",
            c"(Landroid/net/Network;)Landroid/net/LinkProperties;",
            &[obj(active.ptr)],
        )?;
        let servers = self.object(
            props.ptr,
            c"android/net/LinkProperties",
            c"getDnsServers",
            c"()Ljava/util/List;",
        )?;
        let mut ips = Vec::new();
        for i in 0..self.list_len(servers.ptr)?.min(16) {
            let address = self.list_get(servers.ptr, i)?;
            let s = copy_string(self.object(
                address.ptr,
                c"java/net/InetAddress",
                c"getHostAddress",
                c"()Ljava/lang/String;",
            )?)?;
            if let Ok(ip) = s.parse::<IpAddr>() {
                ips.push(ip);
            }
        }
        Ok(ips)
    }
    pub(super) fn establish(&self, service: &Service, mut options: VpnOptions) -> Result<OwnedFd> {
        let context = service.java.local(self.0)?;
        let context = context.0.ptr;
        let b = self.construct(BUILDER, c"(Landroid/net/VpnService;)V", &[obj(context)])?;
        let set = |method: &CStr, sig: &CStr, args: &[JValue]| {
            self.call(b.ptr, BUILDER, method, sig, args).map(drop)
        };
        let session = new_key(self.0, &options.session)?;
        let string = c"(Ljava/lang/String;)Landroid/net/VpnService$Builder;";
        let number = c"(I)Landroid/net/VpnService$Builder;";
        let boolean = c"(Z)Landroid/net/VpnService$Builder;";
        set(c"setSession", string, &[obj(session.ptr)])?;
        set(c"setMtu", number, &[int(options.mtu.into())])?;
        set(c"setBlocking", boolean, &[flag(false)])?;
        if service.modern {
            set(c"setMetered", boolean, &[flag(false)])?;
        }
        // A disabled family should continue to use the underlying network,
        // not Android's default black hole for families without a VPN address.
        if !options.ipv4 {
            set(c"allowFamily", number, &[int(2)])?;
        }
        if !options.ipv6 {
            set(c"allowFamily", number, &[int(10)])?;
        }
        if options.addresses.is_empty() {
            if options.ipv4 {
                options
                    .addresses
                    .push((Ipv4Addr::new(10, 111, 0, 1).into(), 32));
            }
            if options.ipv6 {
                options
                    .addresses
                    .push((Ipv6Addr::new(0xfd67, 0x7601, 0, 0, 0, 0, 0, 1).into(), 128));
            }
        }
        let custom_routes = !options.routes.is_empty();
        if options.dns.is_empty() {
            options.dns = VpnOptions::TUNNEL_DNS
                .into_iter()
                .filter(|ip| enabled(&options, *ip))
                .collect();
            if custom_routes {
                // The resolver must be inside the tunnel to reach the worker.
                for ip in options.dns.clone() {
                    options.routes.push((ip, if ip.is_ipv4() { 32 } else { 128 }));
                }
            }
        }
        if options.routes.is_empty() {
            if options.ipv4 {
                options.routes.push((Ipv4Addr::UNSPECIFIED.into(), 0));
            }
            if options.ipv6 {
                options.routes.push((Ipv6Addr::UNSPECIFIED.into(), 0));
            }
        }
        for (method, entries) in [
            (c"addAddress", &options.addresses),
            (c"addRoute", &options.routes),
        ] {
            for (ip, len) in entries {
                let text = new_key(self.0, &ip.to_string())?;
                set(
                    method,
                    c"(Ljava/lang/String;I)Landroid/net/VpnService$Builder;",
                    &[obj(text.ptr), int((*len).into())],
                )?;
            }
        }
        for ip in &options.dns {
            let text = new_key(self.0, &ip.to_string())?;
            set(c"addDnsServer", string, &[obj(text.ptr)])?;
        }
        let own = copy_string(self.object(
            context,
            CONTEXT,
            c"getPackageName",
            c"()Ljava/lang/String;",
        )?)?;
        let (method, packages) = if options.only_apps.is_empty() {
            options.except_apps.push(own);
            (c"addDisallowedApplication", options.except_apps)
        } else {
            // Never broaden a self-only allow list into an all-apps VPN.
            options.only_apps.retain(|name| name != &own);
            if options.only_apps.is_empty() {
                return Err(Error::InvalidServiceRequest);
            }
            (c"addAllowedApplication", options.only_apps)
        };
        for name in packages {
            let text = new_key(self.0, &name)?;
            set(method, string, &[obj(text.ptr)])?;
        }
        let pfd = self.object(
            b.ptr,
            BUILDER,
            c"establish",
            c"()Landroid/os/ParcelFileDescriptor;",
        )?;
        let fd = self.number(
            pfd.ptr,
            c"android/os/ParcelFileDescriptor",
            c"detachFd",
            c"()I",
            &[],
        )?;
        if fd < 0 {
            return Err(Error::InvalidDocumentDescriptor);
        }
        // SAFETY: detachFd transferred exclusive ownership of the TUN.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}
