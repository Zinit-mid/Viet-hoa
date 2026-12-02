use super::{Clip, PreviewError};
use std::{
    cell::UnsafeCell,
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    Media::{
        Audio::{
            waveOutClose, waveOutGetErrorTextW, waveOutGetPosition, waveOutOpen, waveOutPause,
            waveOutPrepareHeader, waveOutReset, waveOutRestart, waveOutUnprepareHeader,
            waveOutWrite, CALLBACK_EVENT, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVERR_STILLPLAYING,
            WAVE_MAPPER,
        },
        MMTIME, TIME_BYTES, TIME_MS, TIME_SAMPLES,
    },
    System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject},
};

struct Block {
    // WinMM updates the header asynchronously and reads PCM until unprepare succeeds.
    header: Box<UnsafeCell<WAVEHDR>>,
    _pcm: Box<[i16]>,
}

pub(super) struct Session {
    device: HWAVEOUT,
    completion: Option<OwnedHandle>,
    block: Option<Block>,
    sample_rate: u32,
    offset: usize,
}

impl Session {
    pub(super) fn open(clip: &Clip, offset: usize) -> Result<Self, PreviewError> {
        // SAFETY: Unnamed auto-reset event with the default security attributes.
        let event = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
        if event.is_null() {
            return Err(PreviewError::AudioDevice(
                io::Error::last_os_error().to_string(),
            ));
        }
        // SAFETY: CreateEventW returned a new handle whose lifetime we own.
        let completion = unsafe { OwnedHandle::from_raw_handle(event) };
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 1,
            nSamplesPerSec: clip.sample_rate,
            nAvgBytesPerSec: clip.sample_rate * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut device = ptr::null_mut();
        // SAFETY: The format and output pointer are valid for the call. The event stays alive
        // until the device is closed.
        let code = unsafe {
            waveOutOpen(
                &mut device,
                WAVE_MAPPER,
                &format,
                event as usize,
                0,
                CALLBACK_EVENT,
            )
        };
        if code != 0 {
            return Err(PreviewError::AudioDevice(message("waveOutOpen", code)));
        }
        let mut session = Self {
            device,
            completion: Some(completion),
            block: None,
            sample_rate: clip.sample_rate,
            offset,
        };
        session.queue(clip, offset)?;
        Ok(session)
    }

    fn event(&self) -> Result<std::os::windows::io::RawHandle, PreviewError> {
        self.completion
            .as_ref()
            .map(AsRawHandle::as_raw_handle)
            .ok_or_else(|| PreviewError::AudioStream("Thiếu sự kiện WinMM".into()))
    }

    fn queue(&mut self, clip: &Clip, offset: usize) -> Result<(), PreviewError> {
        let mut pcm: Box<[i16]> = clip.samples[offset..]
            .iter()
            .map(|&value| (value * 32768.0).round() as i16)
            .collect();
        let buffer_len =
            u32::try_from(mem::size_of_val(pcm.as_ref())).map_err(|_| PreviewError::InvalidPcm)?;
        let header = Box::new(UnsafeCell::new(WAVEHDR {
            lpData: pcm.as_mut_ptr().cast(),
            dwBufferLength: buffer_len,
            ..WAVEHDR::default()
        }));
        let event = self.event()?;
        // SAFETY: The event is owned by this session. Clear notifications from open/reset
        // before submitting the new block.
        if unsafe { ResetEvent(event) } == 0 {
            return Err(PreviewError::AudioStream(
                io::Error::last_os_error().to_string(),
            ));
        }
        let header_ptr = header.get();
        // SAFETY: Both allocations are stable. After prepare succeeds, retain them until
        // unprepare succeeds, including on write errors.
        checked("waveOutPrepareHeader", unsafe {
            waveOutPrepareHeader(self.device, header_ptr, HEADER_SIZE)
        })?;
        self.block = Some(Block { header, _pcm: pcm });
        checked("waveOutWrite", unsafe {
            waveOutWrite(self.device, header_ptr, HEADER_SIZE)
        })?;
        self.offset = offset;
        Ok(())
    }

    fn release_block(&mut self) -> Result<bool, PreviewError> {
        let Some(block) = self.block.as_ref() else {
            return Ok(true);
        };
        // SAFETY: This session owns the device and still retains the exact prepared header.
        // WinMM returns WAVERR_STILLPLAYING if it still owns the block.
        let code = unsafe { waveOutUnprepareHeader(self.device, block.header.get(), HEADER_SIZE) };
        if code == WAVERR_STILLPLAYING {
            return Ok(false);
        }
        checked("waveOutUnprepareHeader", code)?;
        self.block = None;
        Ok(true)
    }

    pub(super) fn seek(
        &mut self,
        clip: &Clip,
        offset: usize,
        paused: bool,
    ) -> Result<(), PreviewError> {
        // SAFETY: All operations on the device and buffer originate on the same worker.
        checked("waveOutReset", unsafe { waveOutReset(self.device) })?;
        if !self.release_block()? {
            return Err(PreviewError::AudioStream(
                "WinMM chưa trả bộ đệm sau khi dừng".into(),
            ));
        }
        if paused {
            self.pause()?;
        } else {
            self.resume()?;
        }
        self.queue(clip, offset)
    }

    pub(super) fn pause(&self) -> Result<(), PreviewError> {
        // SAFETY: This session owns the open device.
        checked("waveOutPause", unsafe { waveOutPause(self.device) })
    }

    pub(super) fn resume(&self) -> Result<(), PreviewError> {
        // SAFETY: This session owns the open device.
        checked("waveOutRestart", unsafe { waveOutRestart(self.device) })
    }

    pub(super) fn position(&self) -> Result<f64, PreviewError> {
        let mut time = MMTIME {
            wType: TIME_SAMPLES,
            ..MMTIME::default()
        };
        // SAFETY: The output buffer has the correct size. Read the union only according to
        // the format reported by the driver.
        checked("waveOutGetPosition", unsafe {
            waveOutGetPosition(self.device, &mut time, mem::size_of::<MMTIME>() as u32)
        })?;
        let rate = f64::from(self.sample_rate);
        let elapsed = unsafe {
            match time.wType {
                TIME_SAMPLES => f64::from(time.u.sample) / rate,
                TIME_BYTES => f64::from(time.u.cb) / (rate * 2.0),
                TIME_MS => f64::from(time.u.ms) / 1000.0,
                _ => {
                    return Err(PreviewError::AudioStream(
                        "WinMM trả về đơn vị thời gian không hỗ trợ".into(),
                    ))
                }
            }
        };
        Ok(self.offset as f64 / rate + elapsed)
    }

    pub(super) fn progress(&mut self) -> Result<Option<f64>, PreviewError> {
        if self.block.is_none() {
            return Ok(None);
        }
        let event = self.event()?;
        // SAFETY: This is a zero-timeout poll of the live completion event.
        match unsafe { WaitForSingleObject(event, 0) } {
            WAIT_OBJECT_0 if self.release_block()? => return Ok(None),
            WAIT_OBJECT_0 | WAIT_TIMEOUT => {}
            _ => {
                return Err(PreviewError::AudioStream(
                    io::Error::last_os_error().to_string(),
                ))
            }
        }
        self.position().map(Some)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: Reset returns queued buffers. If a driver error prevents unprepare from
        // releasing one, keep the allocations alive to avoid leaving dangling driver pointers.
        if self.block.is_some() {
            unsafe { waveOutReset(self.device) };
            if !matches!(self.release_block(), Ok(true)) {
                mem::forget(self.block.take());
            }
        }
        if unsafe { waveOutClose(self.device) } != 0 {
            // A device that has not closed may still signal its event.
            mem::forget(self.completion.take());
        }
    }
}

const HEADER_SIZE: u32 = mem::size_of::<WAVEHDR>() as u32;

fn checked(operation: &str, code: u32) -> Result<(), PreviewError> {
    if code == 0 {
        Ok(())
    } else {
        Err(PreviewError::AudioStream(message(operation, code)))
    }
}

fn message(operation: &str, code: u32) -> String {
    let mut text = [0u16; 256];
    // SAFETY: The buffer is writable and the length is provided in UTF-16 code units.
    let result = unsafe { waveOutGetErrorTextW(code, text.as_mut_ptr(), text.len() as u32) };
    if result != 0 {
        return format!("{operation} ({code})");
    }
    let len = text
        .iter()
        .position(|&value| value == 0)
        .unwrap_or(text.len());
    format!(
        "{operation} ({code}): {}",
        String::from_utf16_lossy(&text[..len])
    )
}
