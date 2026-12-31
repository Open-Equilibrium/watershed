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

def watch(platform,wid,rect,action,tail):
    if platform=='android':return action(),None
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
                    value=zlib.crc32(read())
                    after=time.perf_counter()
                    samples.append((before,after,value))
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
    return result,[[round((a-origin)*1000,2),round((b-origin)*1000,2),v] for a,b,v in samples]
