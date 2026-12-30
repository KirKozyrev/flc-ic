use super::Asset;
use std::io;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::Com::{IStream, StructuredStorage::CreateStreamOnHGlobal};
use windows::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::Owned;

// Only the unlocked, exclusively owned allocation crosses threads. No COM pointer does.
pub(super) struct Body {
    memory: Owned<HGLOBAL>,
    pub size: usize,
}

unsafe impl Send for Body {}

impl Body {
    pub fn read(asset: &Asset, cancelled: impl Fn() -> bool) -> io::Result<Self> {
        if cancelled() {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let (file, size) = asset.open()?;
        // GHND allocates movable, zero-initialized memory; read directly into the response body.
        unsafe {
            let memory = Owned::new(GlobalAlloc(GHND, size).map_err(io::Error::other)?);
            let data = GlobalLock(*memory).cast::<u8>();
            if data.is_null() {
                return Err(io::Error::last_os_error());
            }
            let result =
                asset.read_into(file, std::slice::from_raw_parts_mut(data, size), cancelled);
            let _ = GlobalUnlock(*memory);
            result?;
            Ok(Self { memory, size })
        }
    }

    pub fn into_stream(self) -> windows::core::Result<IStream> {
        unsafe {
            let stream = CreateStreamOnHGlobal(*self.memory, true)?;
            // The stream now owns the allocation; its last COM reference frees it.
            std::mem::forget(self.memory);
            stream.SetSize(self.size as u64)?;
            Ok(stream)
        }
    }
}
