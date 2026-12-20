// Explorer creates one apartment-bound handler per stream.
#define NOMINMAX
#include <windows.h>
#include <propsys.h>
#include <thumbcache.h>
#include <new>
#include <stdint.h>

extern "C" uint32_t play198x_ilbm(const BYTE*, size_t, UINT, BYTE*, size_t);

static const CLSID provider = {0x7174325a, 0x7161, 0x4ec1,
    {0xa3, 0xfe, 0xff, 0xa7, 0x06, 0x58, 0x2b, 0xe2}};
static LONG live = 0;
static constexpr ULONG max_input = 8 * 1024 * 1024;
static constexpr UINT max_side = 512;

struct Buffer {
    BYTE* data;
    explicit Buffer(size_t n) : data(static_cast<BYTE*>(HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, n))) {}
    ~Buffer() { if (data) HeapFree(GetProcessHeap(), 0, data); }
    Buffer(const Buffer&) = delete;
    Buffer& operator=(const Buffer&) = delete;
};

class Thumbnail final : public IThumbnailProvider, public IInitializeWithStream {
    LONG refs = 1;
    IStream* stream = nullptr;
public:
    Thumbnail() { InterlockedIncrement(&live); }
    ~Thumbnail() {
        if (stream) stream->Release();
        InterlockedDecrement(&live);
    }

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid == IID_IUnknown || iid == __uuidof(IThumbnailProvider))
            *out = static_cast<IThumbnailProvider*>(this);
        else if (iid == __uuidof(IInitializeWithStream))
            *out = static_cast<IInitializeWithStream*>(this);
        else return E_NOINTERFACE;
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&refs); }
    ULONG STDMETHODCALLTYPE Release() override {
        LONG n = InterlockedDecrement(&refs);
        if (!n) delete this;
        return n;
    }
    HRESULT STDMETHODCALLTYPE Initialize(IStream* source, DWORD) override {
        if (!source) return E_POINTER;
        if (stream) return HRESULT_FROM_WIN32(ERROR_ALREADY_INITIALIZED);
        source->AddRef();
        stream = source;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetThumbnail(UINT cx, HBITMAP* bitmap, WTS_ALPHATYPE* alpha) override {
        if (!bitmap || !alpha) return E_POINTER;
        *bitmap = nullptr;
        *alpha = WTSAT_UNKNOWN;
        if (!stream) return E_UNEXPECTED;
        if (!cx) return E_INVALIDARG;
        STATSTG info{};
        HRESULT hr = stream->Stat(&info, STATFLAG_NONAME);
        if (FAILED(hr)) return hr;
        if (info.cbSize.QuadPart < 12 || info.cbSize.QuadPart > max_input)
            return HRESULT_FROM_WIN32(ERROR_INVALID_DATA);
        const ULONG len = info.cbSize.LowPart;
        Buffer input(len);
        if (!input.data) return E_OUTOFMEMORY;
        hr = stream->Seek({}, STREAM_SEEK_SET, nullptr);
        if (FAILED(hr)) return hr;
        ULONG read = 0;
        hr = stream->Read(input.data, len, &read);
        if (FAILED(hr) || read != len) return STG_E_READFAULT;

        const UINT side = cx < max_side ? cx : max_side;
        const size_t capacity = side * side * 4;
        Buffer pixels(capacity);
        if (!pixels.data) return E_OUTOFMEMORY;
        const auto size = play198x_ilbm(input.data, len, side, pixels.data, capacity);
        const UINT w = size >> 16, h = size & 0xffff;
        if (!w || !h || w > side || h > side) return HRESULT_FROM_WIN32(ERROR_INVALID_DATA);

        BITMAPINFO bmi{};
        auto& header = bmi.bmiHeader;
        header.biSize = sizeof(header);
        header.biWidth = static_cast<LONG>(w);
        header.biHeight = -static_cast<LONG>(h);
        header.biPlanes = 1;
        header.biBitCount = 32;
        header.biCompression = BI_RGB;
        void* bits = nullptr;
        auto dib = CreateDIBSection(nullptr, &bmi, DIB_RGB_COLORS, &bits, nullptr, 0);
        if (!dib) return E_OUTOFMEMORY;
        CopyMemory(bits, pixels.data, w * h * 4);
        *bitmap = dib;
        *alpha = WTSAT_RGB;
        return S_OK;
    }
};

class Factory final : public IClassFactory {
    LONG refs = 1;
public:
    Factory() { InterlockedIncrement(&live); }
    ~Factory() { InterlockedDecrement(&live); }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid != IID_IUnknown && iid != IID_IClassFactory) return E_NOINTERFACE;
        *out = static_cast<IClassFactory*>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&refs); }
    ULONG STDMETHODCALLTYPE Release() override {
        LONG n = InterlockedDecrement(&refs);
        if (!n) delete this;
        return n;
    }
    HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown* outer, REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (outer) return CLASS_E_NOAGGREGATION;
        auto object = new (std::nothrow) Thumbnail;
        if (!object) return E_OUTOFMEMORY;
        HRESULT hr = object->QueryInterface(iid, out);
        object->Release();
        return hr;
    }
    HRESULT STDMETHODCALLTYPE LockServer(BOOL lock) override {
        if (lock) InterlockedIncrement(&live);
        else InterlockedDecrement(&live);
        return S_OK;
    }
};

extern "C" HRESULT WINAPI DllCanUnloadNow() {
    return InterlockedCompareExchange(&live, 0, 0) == 0 ? S_OK : S_FALSE;
}
extern "C" HRESULT WINAPI DllGetClassObject(REFCLSID cls, REFIID iid, void** out) {
    if (!out) return E_POINTER;
    *out = nullptr;
    if (cls != provider) return CLASS_E_CLASSNOTAVAILABLE;
    auto factory = new (std::nothrow) Factory;
    if (!factory) return E_OUTOFMEMORY;
    HRESULT hr = factory->QueryInterface(iid, out);
    factory->Release();
    return hr;
}
