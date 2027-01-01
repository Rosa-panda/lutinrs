"""Independent stdlib validation of public Rust example's generated files."""
import base64
import json
import pathlib
import struct
import sys
import zlib

def check_glb(path):
    data = path.read_bytes()
    magic, version, total, n, kind = struct.unpack_from("<4sIII4s", data)
    assert (magic, version, total, kind) == (b"glTF", 2, len(data), b"JSON")
    doc = json.loads(data[20:20+n])
    binary_n, binary_kind = struct.unpack_from("<I4s", data, 20+n)
    assert binary_kind == b"BIN\0" and 28+n+binary_n == len(data)
    assert doc["buffers"][0]["byteLength"] == binary_n
    for accessor in doc["accessors"]:
        view = doc["bufferViews"][accessor["bufferView"]]
        assert view["byteOffset"] % 4 == 0
        assert view["byteOffset"] + view["byteLength"] <= binary_n
        components = {"SCALAR": 1, "VEC2": 2, "VEC3": 3}[accessor["type"]]
        assert accessor["componentType"] in (5125, 5126)
        assert accessor["count"] * components * 4 == view["byteLength"]
    assert doc["nodes"] and doc["meshes"]
    print(path.name, len(doc["nodes"]), "nodes,",len(doc["meshes"]), "meshes")

def check_png(path, dimensions=(256,256)):
    data = path.read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    pos = 8
    compressed = bytearray()
    width = height = 0
    while pos < len(data):
        n, kind = struct.unpack_from(">I4s", data, pos)
        content = data[pos+8:pos+8+n]
        crc, = struct.unpack_from(">I", data, pos+8+n)
        assert zlib.crc32(kind+content) == crc
        if kind == b"IHDR":
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">2I5B", content)
            assert (depth, color, compression, filtering, interlace) == (8,2,0,0,0)
        if kind == b"IDAT":
            compressed.extend(content)
        pos += 12+n
    raw = zlib.decompress(compressed)
    assert (width, height) == dimensions
    stride = width*3+1
    assert len(raw) == stride*height
    count = 0
    for row in range(height):
        assert raw[row*stride] == 0
        for x in range(width):
            p = row*stride+1+x*3
            count += raw[p:p+3] != b"\xeb\xeb\xeb"
    assert width*height*0.03 < count < width*height*0.9
    print(path.name, count, "foreground pixels")
    # CI logs carry a compact real rendered thumbnail for headless inspection.
    if path.stem.endswith("_studio") or path.stem.endswith("-views"):
        step = 4
        tw, th = width // step, height // step
        thumb = bytearray()
        for y in range(th):
            thumb.append(0)
            for x in range(tw):
                p = (y*step+step//2)*stride+1+(x*step+step//2)*3
                thumb.extend(raw[p:p+3])
        def chunk(kind, content):
            return struct.pack(">I", len(content))+kind+content+struct.pack(">I", zlib.crc32(kind+content))
        preview = b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">2I5B",tw,th,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(thumb))+chunk(b"IEND",b"")
        print("PREVIEW_PNG", path.stem, base64.b64encode(preview).decode("ascii"))

folder = pathlib.Path(sys.argv[1])
for name in ("fox", "tree", "material_reference", "desk_study"):
    check_glb(folder / f"{name}.glb")
    for view in ("front", "side", "back", "isometric"):
        check_png(folder / f"{name}_{view}.png")
    check_png(folder / f"{name}_studio.png", (1024,1024))

check_glb(folder / "pollen-scout.glb")
check_png(folder / "pollen-scout-views.png", (1024,1024))
