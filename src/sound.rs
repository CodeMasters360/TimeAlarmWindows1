const SAMPLE_RATE: u32 = 22050;

fn tone(samples: &mut Vec<i16>, freq: f64, millis: u32) {
    let count = (SAMPLE_RATE as u64 * millis as u64 / 1000) as usize;
    let fade = (SAMPLE_RATE as usize * 6) / 1000;
    for i in 0..count {
        let t = i as f64 / SAMPLE_RATE as f64;
        let mut amp = 0.55;
        if i < fade {
            amp *= i as f64 / fade as f64;
        } else if i + fade > count {
            amp *= (count - i) as f64 / fade as f64;
        }
        let v = (2.0 * std::f64::consts::PI * freq * t).sin() * amp;
        samples.push((v * i16::MAX as f64) as i16);
    }
}

fn silence(samples: &mut Vec<i16>, millis: u32) {
    let count = (SAMPLE_RATE as u64 * millis as u64 / 1000) as usize;
    samples.extend(std::iter::repeat(0i16).take(count));
}

pub fn build_wav() -> Vec<u8> {
    let mut samples: Vec<i16> = Vec::new();
    for _ in 0..3 {
        tone(&mut samples, 1175.0, 110);
        silence(&mut samples, 70);
        tone(&mut samples, 1568.0, 110);
        silence(&mut samples, 160);
    }
    silence(&mut samples, 700);

    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

#[cfg(windows)]
mod imp {
    use std::ptr::null_mut;
    use std::sync::OnceLock;
    use winapi::um::playsoundapi::{
        PlaySoundW, SND_ASYNC, SND_LOOP, SND_MEMORY, SND_NODEFAULT, SND_PURGE,
    };

    static WAV: OnceLock<Vec<u8>> = OnceLock::new();

    pub fn start_loop() {
        let wav = WAV.get_or_init(super::build_wav);
        unsafe {
            PlaySoundW(
                wav.as_ptr() as *const u16,
                null_mut(),
                SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT,
            );
        }
    }

    pub fn stop() {
        unsafe {
            PlaySoundW(std::ptr::null(), null_mut(), SND_PURGE);
        }
    }
}

#[cfg(windows)]
pub use imp::{start_loop, stop};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_consistent() {
        let wav = build_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(wav.len(), 44 + data_len);
        let riff_len = u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]) as usize;
        assert_eq!(riff_len, wav.len() - 8);
    }
}
