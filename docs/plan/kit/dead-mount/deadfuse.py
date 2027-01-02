# A directory that never answers: a FUSE file system whose server reads each request but the first and says nothing.
import ctypes, os, struct, sys
libc = ctypes.CDLL(None, use_errno=True)
at = sys.argv[1]
fd = os.open("/dev/fuse", os.O_RDWR)
opts = f"fd={fd},rootmode=40000,user_id=0,group_id=0,allow_other"
if libc.mount(b"dead", at.encode(), b"fuse", 0, opts.encode()) != 0:
    sys.exit(f"mount: {os.strerror(ctypes.get_errno())}")
print("mounted", flush=True)
while True:
    req = os.read(fd, 1 << 20)
    length, op, unique = struct.unpack("<IIQ", req[:16])
    if op == 26:  # INIT
        body = struct.pack("<IIIIHHI", 7, 31, 65536, 0, 12, 10, 4096) + b"\0" * 40
        os.write(fd, struct.pack("<IiQ", 16 + len(body), 0, unique) + body)
    else:
        print("request", op, flush=True)
