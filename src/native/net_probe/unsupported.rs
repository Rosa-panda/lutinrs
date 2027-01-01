use super::*;
fn unavailable<T>() -> io::Result<T> {
    Err(io::Error::new(
        ErrorKind::Unsupported,
        "socket probes run only on Android or Linux",
    ))
}
pub(super) struct Interest;
impl Interest {
    pub fn read(_: &UdpSocket) -> Self {
        Self
    }
    pub fn stream(_: &TcpStream, _: bool) -> Self {
        Self
    }
    pub fn ready(&self) -> bool {
        false
    }
}
pub(super) fn wait(_: &mut [Interest], _: Duration) -> io::Result<()> {
    unavailable()
}
pub(super) fn udp(_: &Probe<'_>, _: IpAddr) -> io::Result<UdpSocket> {
    unavailable()
}
pub(super) fn echo(_: &Probe<'_>, _: IpAddr, _: bool) -> io::Result<UdpSocket> {
    unavailable()
}
pub(super) fn stream(
    _: &Probe<'_>,
    _: SocketAddr,
    _: bool,
) -> io::Result<(TcpStream, io::Result<()>)> {
    unavailable()
}
pub(super) fn trace_options(_: &UdpSocket, _: bool, _: u8) -> io::Result<()> {
    unavailable()
}
pub(super) fn offender(_: &UdpSocket, _: bool) -> io::Result<Option<(IpAddr, u8, u8)>> {
    unavailable()
}
pub(super) fn multicast(_: &UdpSocket, _: Ipv4Addr) -> io::Result<()> {
    unavailable()
}
