"""Regenerate the original inventory glyph (64×64, no third-party assets)."""
from pathlib import Path
import struct, zlib
out=Path(__file__).resolve().parents[1]/"crates/lpm-desktop/icons"
def chunk(t,d):
 return struct.pack(">I",len(d))+t+d+struct.pack(">I",zlib.crc32(t+d))
def color(x,y):
 if not (3<=x<61 and 3<=y<61): return bytes((0,0,0,0))
 if 14<=x<=49 and any(lo<=y<=lo+3 for lo in (19,30,41)):
  return bytes((113,232,205,255))
 if 14<=x<=17 and 19<=y<=44: return bytes((113,232,205,255))
 return bytes((23,45,60,255))
pixels=b"".join(bytes([0])+b"".join(color(x,y) for x in range(64)) for y in range(64))
png=bytes.fromhex("89504e470d0a1a0a")+chunk(b"IHDR",struct.pack(">IIBBBBB",64,64,8,6,0,0,0))+chunk(b"IDAT",zlib.compress(pixels,9))+chunk(b"IEND",b"")
out.mkdir(parents=True,exist_ok=True)
(out/"icon.png").write_bytes(png)
(out/"icon.ico").write_bytes(struct.pack("<HHHBBBBHHII",0,1,1,64,64,0,0,1,32,len(png),22)+png)
