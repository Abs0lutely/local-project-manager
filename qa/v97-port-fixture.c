/* Self-authored Windows qualification fixture; no network traffic. It accepts
 * exactly a literal loopback and port, uses exclusive bind, writes an own
 * marker, closes, and exits. Never runs real software or contacts a peer. */
#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
int main(int argc,char **argv) {
 if(argc!=7 || strcmp(argv[1],"--host") || strcmp(argv[3],"--port") ||
    strcmp(argv[5],"literal") || strcmp(argv[6],"constant"))return 10;
 char *end;unsigned long p=strtoul(argv[4],&end,10);if(*end||p<1||p>65535)return 11;
 int v6=!strcmp(argv[2],"::1");if(!v6&&strcmp(argv[2],"127.0.0.1"))return 12;
 WSADATA d;if(WSAStartup(MAKEWORD(2,2),&d))return 13;
 SOCKET s=WSASocketW(v6?AF_INET6:AF_INET,SOCK_STREAM,IPPROTO_TCP,NULL,0,WSA_FLAG_NO_HANDLE_INHERIT);
 if(s==INVALID_SOCKET){WSACleanup();return 14;}
 int one=1,ok=0;
 if(setsockopt(s,SOL_SOCKET,SO_EXCLUSIVEADDRUSE,(const char*)&one,sizeof(one))==0){
  if(v6){
   struct sockaddr_in6 a={0};a.sin6_family=AF_INET6;a.sin6_port=htons((u_short)p);a.sin6_addr.s6_addr[15]=1;
   if(setsockopt(s,IPPROTO_IPV6,IPV6_V6ONLY,(const char*)&one,sizeof(one))==0)ok=bind(s,(struct sockaddr*)&a,sizeof(a))==0;
  }else{
   struct sockaddr_in a={0};a.sin_family=AF_INET;a.sin_port=htons((u_short)p);a.sin_addr.s_addr=htonl(0x7f000001);
   ok=bind(s,(struct sockaddr*)&a,sizeof(a))==0;
  }
 }
 if(!ok){closesocket(s);WSACleanup();return 15;}
 uint32_t record[3]={GetCurrentProcessId(),(uint32_t)p,(uint32_t)v6};DWORD written=0;
 HANDLE f=CreateFileW(L"V97-OWN-MARKER.bin",GENERIC_WRITE,0,NULL,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,NULL);
 if(f==INVALID_HANDLE_VALUE){closesocket(s);WSACleanup();return 16;}
 BOOL w=WriteFile(f,record,sizeof(record),&written,NULL);CloseHandle(f);
 Sleep(300);
 closesocket(s);WSACleanup();return w&&written==sizeof(record)?0:17;
}
