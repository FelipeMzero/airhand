use std::mem::size_of;
use std::time::Instant;

use airhand_proto::session::{Codec, DisplayInfo, EncoderInfo};
use anyhow::{Result, anyhow};
use openh264::OpenH264API;
use openh264::encoder::{
    BitRate, Complexity, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, QpRange,
    RateControlMode, SpsPpsStrategy, UsageType, VuiConfig,
};
use openh264::formats::YUVSource;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
};
use yuvutils_rs::{YuvConversionMode, YuvPlanarImageMut, YuvRange, YuvStandardMatrix};

pub fn primary_display() -> DisplayInfo {
    let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(640) as u32;
    let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(480) as u32;
    DisplayInfo {
        index: 0,
        name: "Monitor Principal (GDI)".to_string(),
        x: 0,
        y: 0,
        width: w,
        height: h,
        primary: true,
    }
}

pub fn capture_primary_bgra(buf: &mut Vec<u8>) -> Result<(u32, u32)> {
    let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    if w <= 0 || h <= 0 {
        return Err(anyhow!("invalid screen metrics: {w}x{h}"));
    }
    let (wu, hu) = (w as u32, h as u32);
    let needed = (wu * hu * 4) as usize;
    if buf.len() != needed {
        buf.resize(needed, 0);
    }

    unsafe {
        let hdc_screen = GetDC(std::ptr::null_mut());
        if hdc_screen.is_null() {
            return Err(anyhow!("GetDC failed"));
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_null() {
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err(anyhow!("CreateCompatibleDC failed"));
        }
        let hbm = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbm.is_null() {
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err(anyhow!("CreateCompatibleBitmap failed"));
        }
        let old = SelectObject(hdc_mem, hbm);
        let ok = windows_sys::Win32::Graphics::Gdi::BitBlt(
            hdc_mem,
            0,
            0,
            w,
            h,
            hdc_screen,
            0,
            0,
            SRCCOPY | CAPTUREBLT,
        );
        if ok == 0 {
            SelectObject(hdc_mem, old);
            DeleteObject(hbm);
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err(anyhow!("BitBlt failed"));
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let lines = GetDIBits(
            hdc_mem,
            hbm,
            0,
            h as u32,
            buf.as_mut_ptr().cast(),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        DeleteObject(hbm);
        DeleteDC(hdc_mem);
        ReleaseDC(std::ptr::null_mut(), hdc_screen);

        if lines == 0 {
            return Err(anyhow!("GetDIBits failed"));
        }
    }

    Ok((wu, hu))
}

struct I420 {
    width: u32,
    height: u32,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

impl YUVSource for I420 {
    fn dimensions(&self) -> (usize, usize) {
        (self.width as usize, self.height as usize)
    }
    fn strides(&self) -> (usize, usize, usize) {
        let c = self.width.div_ceil(2) as usize;
        (self.width as usize, c, c)
    }
    fn y(&self) -> &[u8] {
        &self.y
    }
    fn u(&self) -> &[u8] {
        &self.u
    }
    fn v(&self) -> &[u8] {
        &self.v
    }
}

pub struct EncodedFrame {
    pub data: Vec<u8>,
    pub key: bool,
}

pub struct XpEncoder {
    enc: Encoder,
    yuv: I420,
    pub info: EncoderInfo,
    epoch: Instant,
}

impl XpEncoder {
    pub fn new(w: u32, h: u32, fps: u8, kbps: u32) -> Result<Self> {
        let w_even = w & !1;
        let h_even = h & !1;
        let cfg = EncoderConfig::new()
            .usage_type(UsageType::ScreenContentRealTime)
            .rate_control_mode(RateControlMode::Bitrate)
            .bitrate(BitRate::from_bps(kbps.saturating_mul(1000)))
            .max_frame_rate(FrameRate::from_hz(fps.max(1) as f32))
            .skip_frames(false)
            .complexity(Complexity::Low)
            .qp(QpRange::new(16, 42))
            .sps_pps_strategy(SpsPpsStrategy::ConstantId)
            .intra_frame_period(IntraFramePeriod::from_num_frames(0))
            .scene_change_detect(true)
            .adaptive_quantization(false)
            .background_detection(false)
            .vui(VuiConfig::bt709());
        let enc = Encoder::with_api_config(OpenH264API::from_source(), cfg)
            .map_err(|e| anyhow!("can't initialize OpenH264: {e}"))?;
        let (cw, ch) = (w_even.div_ceil(2) as usize, h_even.div_ceil(2) as usize);
        Ok(Self {
            enc,
            yuv: I420 {
                width: w_even,
                height: h_even,
                y: vec![0; (w_even * h_even) as usize],
                u: vec![128; cw * ch],
                v: vec![128; cw * ch],
            },
            info: EncoderInfo {
                codec: Codec::H264,
                name: "OpenH264 (XP GDI)".into(),
                hardware: false,
                width: w_even,
                height: h_even,
                stream: 0,
            },
            epoch: Instant::now(),
        })
    }

    pub fn encode(&mut self, bgra: &[u8], src_stride: u32, force_key: bool) -> Result<Option<EncodedFrame>> {
        let (w, h) = (self.yuv.width, self.yuv.height);
        let cw = w.div_ceil(2);
        let mut planar = YuvPlanarImageMut {
            y_plane: yuvutils_rs::BufferStoreMut::Borrowed(&mut self.yuv.y),
            y_stride: w,
            u_plane: yuvutils_rs::BufferStoreMut::Borrowed(&mut self.yuv.u),
            u_stride: cw,
            v_plane: yuvutils_rs::BufferStoreMut::Borrowed(&mut self.yuv.v),
            v_stride: cw,
            width: w,
            height: h,
        };
        yuvutils_rs::bgra_to_yuv420(
            &mut planar,
            bgra,
            src_stride,
            YuvRange::Limited,
            YuvStandardMatrix::Bt709,
            YuvConversionMode::Balanced,
        )
        .map_err(|e| anyhow!("color conversion failed: {e:?}"))?;

        if force_key {
            self.enc.force_intra_frame();
        }
        let ts = openh264::Timestamp::from_millis(self.epoch.elapsed().as_millis() as u64);
        let bs = self
            .enc
            .encode_at(&self.yuv, ts)
            .map_err(|e| anyhow!("encoding failed: {e}"))?;
        let ft = bs.frame_type();
        if matches!(ft, FrameType::Skip | FrameType::Invalid) {
            return Ok(None);
        }
        let mut data = Vec::with_capacity(64 * 1024);
        bs.write_vec(&mut data);
        if data.is_empty() {
            return Ok(None);
        }
        Ok(Some(EncodedFrame {
            data,
            key: matches!(ft, FrameType::IDR | FrameType::I),
        }))
    }
}
