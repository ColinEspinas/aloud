//! Each way to see a window without bringing it to the front.

use std::{path::Path, time::{Duration, Instant}};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::IDXGIDevice,
            Gdi::*,
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::GetWindowRect,
    },
    core::{Interface, Result, factory},
};

/// Four bytes a pixel: blue, green, red and nothing.
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub bytes: Vec<u8>,
}

impl Picture {
    /// The share of it that isn't black, in hundredths, and whether the
    /// orange surface every window of the trial has is in it.
    pub fn told(&self) -> (usize, bool) {
        let pixels = self.bytes.len() / 4;
        let lit = self.bytes.as_chunks::<4>().0.iter().filter(|one| one[..3] != [0, 0, 0]).count();
        let near = |one: &[u8; 4]| {
            one[0].abs_diff(0x30) < 6 && one[1].abs_diff(0x90) < 6 && one[2].abs_diff(0xf0) < 6
        };
        let orange = self.bytes.as_chunks::<4>().0.iter().filter(|one| near(one)).count();
        (lit * 100 / pixels.max(1), orange > 2000)
    }

    /// How many of its pixels aren't those of `other`.
    pub fn differs(&self, other: &Self) -> usize {
        if self.bytes.len() != other.bytes.len() {
            return usize::MAX;
        }
        self.bytes.as_chunks::<4>().0.iter().zip(other.bytes.as_chunks::<4>().0).filter(|(a, b)| a[..3] != b[..3]).count()
    }

    pub fn save(&self, to: &Path) {
        let mut file = b"BM".to_vec();
        file.extend((54 + self.bytes.len() as u32).to_le_bytes());
        file.extend([0; 4]);
        file.extend(54_u32.to_le_bytes());
        file.extend(40_u32.to_le_bytes());
        file.extend(self.width.to_le_bytes());
        file.extend((-self.height).to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(32_u16.to_le_bytes());
        file.extend([0; 24]);
        file.extend(&self.bytes);
        let _ = std::fs::write(to, file);
    }
}

/// Asks the window to draw itself, with what the graphics card draws in it.
pub fn printed(window: HWND) -> Option<Picture> {
    let mut rect = RECT::default();
    // SAFETY: each thing made is given back, the bitmap once its pixels are
    // copied.
    unsafe {
        GetWindowRect(window, &mut rect).ok()?;
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let memory = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let before = SelectObject(memory, bitmap.into());
        // Two: what is drawn by the graphics card too.
        let drawn = PrintWindow(window, memory, PRINT_WINDOW_FLAGS(2)).as_bool();
        let bytes = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize).to_vec();
        SelectObject(memory, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        drawn.then_some(Picture { width, height, bytes })
    }
}

/// Asks Windows for what it last composed of the window.
pub fn captured(window: HWND) -> std::result::Result<(Picture, Duration), String> {
    let start = Instant::now();
    let taken = capture(window).map_err(|error| format!("refused: {error}"))?;
    taken.map(|picture| (picture, start.elapsed())).ok_or_else(|| "no picture came".into())
}

fn capture(window: HWND) -> Result<Option<Picture>> {
    // SAFETY: each object is counted, and what is mapped is read before it is
    // unmapped.
    unsafe {
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (Some(device), Some(context)) = (device, context) else { return Ok(None) };
        let shared: IDXGIDevice = device.cast()?;
        let shared: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&shared)?.cast()?;
        let item: GraphicsCaptureItem =
            factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window)?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &shared,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            size,
        )?;
        let (tell, came) = std::sync::mpsc::channel();
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            let _ = tell.send(());
            Ok(())
        }))?;
        let session: GraphicsCaptureSession = pool.CreateCaptureSession(&item)?;
        session.StartCapture()?;
        if came.recv_timeout(Duration::from_millis(1500)).is_err() {
            let _ = session.Close();
            return Ok(None);
        }
        let frame = pool.TryGetNextFrame()?;
        let drawn: ID3D11Texture2D =
            frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
        let mut kind = D3D11_TEXTURE2D_DESC::default();
        drawn.GetDesc(&mut kind);
        kind.Usage = D3D11_USAGE_STAGING;
        kind.BindFlags = 0;
        kind.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        kind.MiscFlags = 0;
        let mut copy = None;
        device.CreateTexture2D(&kind, None, Some(&mut copy))?;
        let Some(copy) = copy else { return Ok(None) };
        context.CopyResource(&copy, &drawn);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let mut bytes = Vec::with_capacity((kind.Width * kind.Height * 4) as usize);
        for row in 0..kind.Height {
            let row = mapped.pData.cast::<u8>().add((row * mapped.RowPitch) as usize);
            bytes.extend_from_slice(std::slice::from_raw_parts(row, kind.Width as usize * 4));
        }
        context.Unmap(&copy, 0);
        let _ = session.Close();
        let _ = pool.Close();
        Ok(Some(Picture { width: kind.Width as i32, height: kind.Height as i32, bytes }))
    }
}
