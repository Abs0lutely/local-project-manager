//! Local TCP exclusive bind observation only. No listen, connect, send,
//! external port enumeration, PID query, or control. The socket is released.
use std::mem::{size_of,zeroed};
use windows_sys::Win32::Networking::WinSock::*;
struct Startup;
impl Drop for Startup{fn drop(&mut self){unsafe{WSACleanup();}}}
struct Sock(SOCKET);
impl Drop for Sock{fn drop(&mut self){unsafe{closesocket(self.0);}}}
fn last()->i32{unsafe{WSAGetLastError()}}
/// Supports only literal IPv4 loopback or IPv6 loopback with V6ONLY.
// port 0 is internal suggestion only; returned port is not reserved.
pub fn exclusive_bind(address:&str,port:u16)->Result<u16,i32>{
 let family=match address{"127.0.0.1"=>AF_INET,"::1"=>AF_INET6,_=>return Err(WSAEINVAL)};
 let mut data:WSADATA=unsafe{zeroed()};let code=unsafe{WSAStartup(0x0202,&mut data)};
 if code!=0{return Err(code)}let _startup=Startup;
 let raw=unsafe{WSASocketW(family as i32,SOCK_STREAM,IPPROTO_TCP,std::ptr::null(),0,WSA_FLAG_NO_HANDLE_INHERIT)};if raw==INVALID_SOCKET{return Err(last())}let sock=Sock(raw);
 let one=1i32;
 if unsafe{setsockopt(sock.0,SOL_SOCKET,SO_EXCLUSIVEADDRUSE,(&one as *const i32).cast(),size_of::<i32>() as i32)}==SOCKET_ERROR{return Err(last())}
 if family==AF_INET{
  let mut addr:SOCKADDR_IN=unsafe{zeroed()};addr.sin_family=AF_INET;addr.sin_port=port.to_be();addr.sin_addr.S_un.S_addr=u32::from_ne_bytes([127,0,0,1]);
  if unsafe{bind(sock.0,(&addr as *const SOCKADDR_IN).cast(),size_of::<SOCKADDR_IN>() as i32)}==SOCKET_ERROR{return Err(last())}
  let mut len=size_of::<SOCKADDR_IN>() as i32;
  if unsafe{getsockname(sock.0,(&mut addr as *mut SOCKADDR_IN).cast(),&mut len)}==SOCKET_ERROR{return Err(last())}
  if len!=size_of::<SOCKADDR_IN>() as i32||addr.sin_family!=AF_INET{return Err(WSAEINVAL)}
  let actual=u16::from_be(addr.sin_port);if actual==0||port!=0&&actual!=port{return Err(WSAEINVAL)}Ok(actual)
 }else{
  if unsafe{setsockopt(sock.0,IPPROTO_IPV6,IPV6_V6ONLY,(&one as *const i32).cast(),size_of::<i32>() as i32)}==SOCKET_ERROR{return Err(last())}
  let mut addr:SOCKADDR_IN6=unsafe{zeroed()};addr.sin6_family=AF_INET6;addr.sin6_port=port.to_be();let mut bytes=[0u8;16];bytes[15]=1;addr.sin6_addr.u.Byte=bytes;
  if unsafe{bind(sock.0,(&addr as *const SOCKADDR_IN6).cast(),size_of::<SOCKADDR_IN6>() as i32)}==SOCKET_ERROR{return Err(last())}
  let mut len=size_of::<SOCKADDR_IN6>() as i32;
  if unsafe{getsockname(sock.0,(&mut addr as *mut SOCKADDR_IN6).cast(),&mut len)}==SOCKET_ERROR{return Err(last())}
  if len!=size_of::<SOCKADDR_IN6>() as i32||addr.sin6_family!=AF_INET6{return Err(WSAEINVAL)}
  let actual=u16::from_be(addr.sin6_port);if actual==0||port!=0&&actual!=port{return Err(WSAEINVAL)}Ok(actual)
 }
}
