//! A design's art as the phone copy carries it: the same GIF at the panel's
//! own 64 by 64 pixels. The art files are that drawing enlarged, so taking
//! one pixel from the middle of each block gives the drawing back exactly.

use std::num::NonZeroU64;

use gif::{ColorOutput, DecodeOptions, Encoder, Frame, MemoryLimit};

const SIDE: u16 = 64;
/// One decoded frame may be this big: 4096 by 4096.
const FRAME_BYTES: u64 = 16 * 1024 * 1024;

/// How one side of the source maps onto the small one.
#[derive(Clone, Copy)]
struct Axis {
    from: u16,
    to: u16,
}

impl Axis {
    /// The source pixel in the middle of small pixel `t`.
    fn middle(self, t: u16) -> u16 {
        ((2 * u32::from(t) + 1) * u32::from(self.from) / (2 * u32::from(self.to))) as u16
    }

    /// The small pixels whose middle falls in `start..start + len`.
    fn within(self, start: u16, len: u16) -> std::ops::Range<u16> {
        let end = u32::from(start) + u32::from(len);
        let inside = |t: &u16| {
            let m = self.middle(*t);
            m >= start && u32::from(m) < end
        };
        let first = (0..self.to).find(inside).unwrap_or(0);
        let n = (first..self.to).take_while(inside).count() as u16;
        first..first + n
    }
}

/// `bytes` (a GIF) no larger than 64 on a side, with at most `frames` of
/// its frames: 1 for a still. Each frame keeps its colours, time and place.
pub fn small(bytes: &[u8], frames: usize) -> Result<Vec<u8>, String> {
    let mut opts = DecodeOptions::new();
    opts.set_color_output(ColorOutput::Indexed);
    opts.set_memory_limit(MemoryLimit::Bytes(
        NonZeroU64::new(FRAME_BYTES).expect("not zero"),
    ));
    let mut src = opts.read_info(bytes).map_err(|e| e.to_string())?;
    let (w, h) = (src.width(), src.height());
    if w == 0 || h == 0 {
        return Err("an image with no pixels".into());
    }
    let big = w.max(h);
    let fit = |n: u16| match big <= SIDE {
        true => n,
        false => (u32::from(n) * u32::from(SIDE) / u32::from(big)).max(1) as u16,
    };
    let (x, y) = (
        Axis {
            from: w,
            to: fit(w),
        },
        Axis {
            from: h,
            to: fit(h),
        },
    );
    let palette = src.global_palette().unwrap_or_default().to_vec();
    let mut out = Vec::new();
    {
        let mut enc = Encoder::new(&mut out, x.to, y.to, &palette).map_err(|e| e.to_string())?;
        if frames > 1 {
            enc.set_repeat(src.repeat()).map_err(|e| e.to_string())?;
        }
        let mut wrote = 0;
        while wrote < frames {
            let Some(f) = src.read_next_frame().map_err(|e| e.to_string())? else {
                break;
            };
            enc.write_frame(&shrunk(f, x, y, palette.is_empty()))
                .map_err(|e| e.to_string())?;
            wrote += 1;
        }
        if wrote == 0 {
            return Err("an image with no frames".into());
        }
    }
    Ok(out)
}

fn shrunk(f: &Frame<'_>, x: Axis, y: Axis, no_palette: bool) -> Frame<'static> {
    let (xs, ys) = (x.within(f.left, f.width), y.within(f.top, f.height));
    let mut small = Frame {
        delay: f.delay,
        dispose: f.dispose,
        transparent: f.transparent,
        palette: f.palette.clone(),
        ..Frame::default()
    };
    if xs.is_empty() || ys.is_empty() {
        // Nothing of it survives: one clear pixel keeps its time.
        small.transparent = Some(0);
        (small.width, small.height) = (1, 1);
        small.buffer = vec![0].into();
        if no_palette && small.palette.is_none() {
            small.palette = Some(vec![0, 0, 0]);
        }
        return small;
    }
    let mut pixels = Vec::with_capacity(xs.len() * ys.len());
    for ty in ys.clone() {
        let row = usize::from(y.middle(ty) - f.top) * usize::from(f.width);
        for tx in xs.clone() {
            let at = row + usize::from(x.middle(tx) - f.left);
            pixels.push(f.buffer.get(at).copied().unwrap_or(0));
        }
    }
    (small.left, small.top) = (xs.start, ys.start);
    (small.width, small.height) = (xs.len() as u16, ys.len() as u16);
    small.buffer = pixels.into();
    small
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use gif::{DisposalMethod, Repeat};

    /// A drawing of `n` pixels a side, each drawn `scale` times over, whose
    /// second frame changes the one block at (1, 0).
    pub fn drawing(n: u16, scale: u16) -> Vec<u8> {
        let palette = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
        let side = n * scale;
        let mut out = Vec::new();
        {
            let mut enc = Encoder::new(&mut out, side, side, &palette).unwrap();
            enc.set_repeat(Repeat::Infinite).unwrap();
            let first: Vec<u8> = (0..side)
                .flat_map(|y| (0..side).map(move |x| ((x / scale + y / scale) % 2) as u8))
                .collect();
            enc.write_frame(&Frame {
                width: side,
                height: side,
                delay: 10,
                buffer: first.into(),
                ..Frame::default()
            })
            .unwrap();
            enc.write_frame(&Frame {
                left: scale,
                width: scale,
                height: scale,
                delay: 20,
                dispose: DisposalMethod::Keep,
                buffer: vec![3; usize::from(scale) * usize::from(scale)].into(),
                ..Frame::default()
            })
            .unwrap();
        }
        out
    }

    pub fn frames(bytes: &[u8]) -> (u16, u16, Vec<Frame<'static>>) {
        let mut opts = DecodeOptions::new();
        opts.set_color_output(ColorOutput::Indexed);
        let mut d = opts.read_info(bytes).unwrap();
        let mut all = Vec::new();
        while let Some(f) = d.read_next_frame().unwrap() {
            all.push(f.clone());
        }
        (d.width(), d.height(), all)
    }

    #[test]
    fn a_drawing_comes_back_at_the_size_it_was_drawn() {
        let s = small(&drawing(64, 8), 1).unwrap();
        let (w, h, fs) = frames(&s);
        assert_eq!((w, h, fs.len()), (64, 64, 1), "a still is one frame");
        assert_eq!(&fs[0].buffer[..4], [0, 1, 0, 1]);
        assert_eq!(&fs[0].buffer[64..68], [1, 0, 1, 0]);
    }

    #[test]
    fn a_moving_drawing_keeps_each_change_where_it_was() {
        let s = small(&drawing(64, 4), usize::MAX).unwrap();
        let (_, _, fs) = frames(&s);
        assert_eq!(fs.len(), 2);
        let f = &fs[1];
        assert_eq!((f.left, f.top, f.width, f.height), (1, 0, 1, 1));
        assert_eq!((f.delay, f.buffer[0]), (20, 3));
    }

    #[test]
    fn a_small_drawing_keeps_its_size_and_what_is_not_a_gif_is_refused() {
        let (w, h, _) = frames(&small(&drawing(16, 1), 1).unwrap());
        assert_eq!((w, h), (16, 16));
        assert!(small(b"not a gif", 1).is_err());
        assert!(small(&drawing(8, 1)[..40], 1).is_err());
    }
}
