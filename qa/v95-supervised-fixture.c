/* Independently authored harmless fixture. Run only in a new G test directory.
 * Writes only a new fixed marker in its working directory; no network,
 * registry, arbitrary path or external processes. Optional timeout sleeps.
 * Compile Windows x64: x86_64-w64-mingw32-gcc -municode -Os -static ... */
#define UNICODE
#include <windows.h>
#include <wchar.h>
int wmain(int argc,wchar_t **argv){
 if(argc!=3||wcscmp(argv[1],L"fixture literal \"quoted\" \\"))return 91;
 if(wcscmp(argv[2],L"ok")&&wcscmp(argv[2],L"exit259")&&wcscmp(argv[2],L"timeout"))return 92;
 HANDLE f=CreateFileW(L"V95-OWN-MARKER.txt",GENERIC_WRITE,0,NULL,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,NULL);
 if(f==INVALID_HANDLE_VALUE)return 93;
 DWORD pid=GetCurrentProcessId(),written=0;
 if(!WriteFile(f,&pid,sizeof(pid),&written,NULL)||written!=sizeof(pid)){CloseHandle(f);return 94;}
 CloseHandle(f);
 if(!wcscmp(argv[2],L"timeout"))Sleep(45000);
 return !wcscmp(argv[2],L"exit259")?259:0;
}
