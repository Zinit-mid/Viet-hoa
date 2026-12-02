use std::{
    io::{self, Write},
    path::Path,
};

pub(crate) fn write_atomic(path: &Path, rate: u32, samples: &[f32]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("thiếu thư mục đầu ra"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut(), rate, samples)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub(crate) fn write(sink: impl Write, rate: u32, samples: &[f32]) -> io::Result<()> {
    let data_bytes = u32::try_from(samples.len())
        .ok()
        .and_then(|len| len.checked_mul(2))
        .and_then(|bytes| bytes.checked_add(36).map(|_| bytes))
        .ok_or_else(|| io::Error::other("WAV vượt giới hạn RIFF"))?;
    let mut sink = io::BufWriter::new(sink);
    sink.write_all(b"RIFF")?;
    sink.write_all(&(36 + data_bytes).to_le_bytes())?;
    sink.write_all(b"WAVEfmt ")?;
    sink.write_all(&16_u32.to_le_bytes())?;
    sink.write_all(&1_u16.to_le_bytes())?; // PCM
    sink.write_all(&1_u16.to_le_bytes())?; // Mono
    sink.write_all(&rate.to_le_bytes())?;
    sink.write_all(&(rate * 2).to_le_bytes())?;
    sink.write_all(&2_u16.to_le_bytes())?; // block align
    sink.write_all(&16_u16.to_le_bytes())?;
    sink.write_all(b"data")?;
    sink.write_all(&data_bytes.to_le_bytes())?;
    for &sample in samples {
        let pcm = (sample * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
        sink.write_all(&pcm.to_le_bytes())?;
    }
    sink.flush()
}
