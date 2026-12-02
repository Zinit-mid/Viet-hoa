use super::{Clip, PreviewError};
use rodio::{buffer::SamplesBuffer, OutputStream, OutputStreamBuilder, Sink};
use std::sync::mpsc::{self, Receiver};

pub(super) struct Session {
    sink: Sink,
    stream: OutputStream,
    device_errors: Receiver<String>,
    offset_sec: f64,
}

impl Session {
    pub(super) fn open(clip: &Clip, offset: usize) -> Result<Self, PreviewError> {
        let (tx, device_errors) = mpsc::sync_channel(1);
        let stream = OutputStreamBuilder::from_default_device()
            .and_then(|builder| {
                builder
                    .with_error_callback(move |error| {
                        let _ = tx.try_send(error.to_string());
                    })
                    .open_stream()
            })
            .map_err(|error| PreviewError::AudioDevice(error.to_string()))?;
        let sink = source(&stream, clip, offset, false);
        Ok(Self {
            sink,
            stream,
            device_errors,
            offset_sec: offset as f64 / f64::from(clip.sample_rate),
        })
    }

    pub(super) fn seek(
        &mut self,
        clip: &Clip,
        offset: usize,
        paused: bool,
    ) -> Result<(), PreviewError> {
        self.sink.stop();
        self.sink = source(&self.stream, clip, offset, paused);
        self.offset_sec = offset as f64 / f64::from(clip.sample_rate);
        Ok(())
    }

    pub(super) fn pause(&self) -> Result<(), PreviewError> {
        self.sink.pause();
        Ok(())
    }

    pub(super) fn resume(&self) -> Result<(), PreviewError> {
        self.sink.play();
        Ok(())
    }

    pub(super) fn position(&self) -> Result<f64, PreviewError> {
        Ok(self.offset_sec + self.sink.get_pos().as_secs_f64())
    }

    pub(super) fn progress(&mut self) -> Result<Option<f64>, PreviewError> {
        if let Ok(error) = self.device_errors.try_recv() {
            return Err(PreviewError::AudioStream(error));
        }
        if self.sink.empty() {
            // Keep the stream alive while the device drains its buffered samples.
            return Ok(None);
        }
        self.position().map(Some)
    }
}

fn source(stream: &OutputStream, clip: &Clip, offset: usize, paused: bool) -> Sink {
    let sink = Sink::connect_new(stream.mixer());
    if paused {
        sink.pause();
    }
    sink.append(SamplesBuffer::new(
        1,
        clip.sample_rate,
        clip.samples[offset..].to_vec(),
    ));
    sink
}
