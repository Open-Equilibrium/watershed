import ctypes as c
import time,threading,zlib
from ctypes import c_void_p as ptr, c_int as integer

def linux(wid,rect):
    lib=c.CDLL('libX11.so.6')
    lib.XOpenDisplay.restype=ptr
    lib.XGetImage.restype=ptr
    class Image(c.Structure):
        _fields_=[('head',integer*4),('data',ptr)]
    display=ptr(lib.XOpenDisplay(None))
    if not display:raise RuntimeError('No display')
    x,y,w,h=rect
    def read():
        p=ptr(lib.XGetImage(display,c.c_ulong(int(wid)),x,y,w,h,c.c_ulong(-1),2))
        if not p:raise RuntimeError('No image')
        try:return c.string_at(Image.from_address(p.value).data,w*h*4)
        finally:lib.XDestroyImage(p)
    return read,lambda:lib.XCloseDisplay(display)

def windows(wid,rect):
    x,y,w,h=rect
    user=c.windll.user32
    gdi=c.windll.gdi32
    for func in [user.GetDC,gdi.CreateCompatibleDC,gdi.CreateCompatibleBitmap,gdi.SelectObject]:func.restype=ptr
    source=ptr(user.GetDC(ptr(int(wid))))
    dc=ptr(gdi.CreateCompatibleDC(source))
    bitmap=ptr(gdi.CreateCompatibleBitmap(source,w,h))
    old=ptr(gdi.SelectObject(dc,bitmap))
    data=c.create_string_buffer(w*h*4)
    def read():
        if not gdi.BitBlt(dc,0,0,w,h,source,x,y,0xCC0020):raise RuntimeError('No pixels')
        if not gdi.GetBitmapBits(bitmap,len(data),data):raise RuntimeError('No bitmap')
        return data.raw
    def close():
        gdi.SelectObject(dc,old)
        gdi.DeleteObject(bitmap)
        gdi.DeleteDC(dc)
        user.ReleaseDC(ptr(int(wid)),source)
    return read,close

def android(wid,rect):
    import struct,subprocess
    x,y,w,h=rect
    def read():
        raw=subprocess.check_output(['adb','exec-out','screencap'],timeout=12)
        wide,high,kind=struct.unpack_from('<III',raw)
        skip=len(raw)-wide*high*4
        if skip not in (12,16) or kind not in (1,2,5):raise RuntimeError('Unknown screen format')
        start=skip+4*(y*wide+x)
        return b''.join(raw[row:row+4*w] for row in range(start,start+4*wide*h,4*wide))
    return read,lambda:None

def lines(frame,width):
    def lane(x):
        data=frame[x*4:]
        return [abs(b-148)<8 and abs(g-31)<8 and abs(r-189)<8 for b,g,r in zip(data[::width*4],data[1::width*4],data[2::width*4])]
    left=lane(4)
    right=lane(16)
    return sum(left),sum(right),sum(i!=j for i,j in zip(left,right))

def watch(platform,wid,rect,action,tail,markers=False):
    started=threading.Event()
    stop=threading.Event()
    samples=[]
    errors=[]
    def record():
        try:
            read,close=globals()[platform](wid,rect)
            try:
                while not stop.is_set():
                    before=time.perf_counter()
                    pixels=read()
                    value=zlib.crc32(pixels)
                    after=time.perf_counter()
                    samples.append((before,after,value,*(lines(pixels,rect[2]) if markers else ())))
                    started.set()
                    time.sleep(.007)
            finally:close()
        except Exception as e:
            errors.append(str(e))
            started.set()
    thread=threading.Thread(target=record)
    thread.start()
    started.wait(5)
    origin=time.perf_counter()
    try:
        result=action()
        time.sleep(tail)
    finally:
        stop.set()
        thread.join()
    if errors:raise RuntimeError(errors)
    return result,[[round((a-origin)*1000,2),round((b-origin)*1000,2),*v] for a,b,*v in samples]
