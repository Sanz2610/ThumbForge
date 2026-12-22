use super::*;
use flate2::{Decompress, FlushDecompress, Status};
use std::io::{BufRead, BufReader};

// Only keep one decoded scanline. Photoshop stores channels in planar order.
// Require a real zlib end marker and checksum; an EOF alone is not success.
pub(super) struct Rows<R> {
    input: BufReader<io::Take<R>>,
    decoder: Decompress,
    ended: bool,
}

impl<R: Read> Rows<R> {
    pub fn new(input: R) -> Self {
        Self {
            input: BufReader::with_capacity(32768, input.take(64 << 20)),
            decoder: Decompress::new(true),
            ended: false,
        }
    }

    fn step(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let src = self.input.fill_buf()?;
        let before = (self.decoder.total_in(), self.decoder.total_out());
        let status = self
            .decoder
            .decompress(src, dst, FlushDecompress::None)
            .map_err(|_| invalid("invalid Photoshop ZIP stream"))?;
        let consumed = (self.decoder.total_in() - before.0) as usize;
        let produced = (self.decoder.total_out() - before.1) as usize;
        self.input.consume(consumed);
        self.ended = status == Status::StreamEnd;
        if !self.ended && consumed == 0 && produced == 0 {
            return Err(invalid("incomplete Photoshop ZIP stream"));
        }
        Ok(produced)
    }

    pub fn read_row(&mut self, mut dst: &mut [u8], plane_start: bool) -> io::Result<()> {
        // Some writers start a fresh stream on a channel boundary. The last
        // trailer can be consumed on the first call for the following plane.
        let mut restart = plane_start;
        while !dst.is_empty() {
            if self.ended {
                if !restart {
                    return Err(invalid("short Photoshop ZIP plane"));
                }
                self.decoder.reset(true);
                self.ended = false;
                restart = false;
            }
            let n = self.step(dst)?;
            if n > 0 {
                restart = false;
            }
            dst = &mut dst[n..];
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<()> {
        while !self.ended {
            if self.step(&mut [0])? != 0 {
                return Err(invalid("oversize Photoshop ZIP stream"));
            }
        }
        Ok(())
    }
}

pub(super) fn undo_prediction(row: &mut [u8], bytes: usize) {
    if bytes == 1 {
        for i in 1..row.len() {
            row[i] = row[i].wrapping_add(row[i - 1]);
        }
    } else {
        let mut value = 0u16;
        for sample in row.chunks_exact_mut(2) {
            value = value.wrapping_add(u16::from_be_bytes([sample[0], sample[1]]));
            sample.copy_from_slice(&value.to_be_bytes());
        }
    }
}
