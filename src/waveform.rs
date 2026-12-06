/// Peak envelope for consecutive slices of the most recent microphone samples.
/// Each bar spans 10 ms at the recorder's sample rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waveform(pub [u8; 7]);

impl Waveform {
    pub fn from_samples(samples: &[i16], samples_per_bar: usize) -> Self {
        let mut waveform = Self::default();
        for (bar, chunk) in waveform
            .0
            .iter_mut()
            .rev()
            .zip(samples.rchunks(samples_per_bar))
        {
            let peak = chunk
                .iter()
                .map(|sample| sample.unsigned_abs())
                .max()
                .unwrap_or(0);
            // Suppress the noise floor and compress the range so normal speech
            // is visible without requiring peaks near digital clipping.
            let amplitude = f32::from(peak.saturating_sub(160)) / 16_000.;
            *bar = (18. * amplitude.sqrt().min(1.)).round() as u8;
        }
        waveform
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn waveform_tracks_recent_input_and_flattens_in_silence() {
        use super::Waveform;
        assert_eq!(Waveform::from_samples(&[0; 14], 2), Waveform::default());
        let samples = [
            i16::MAX,
            i16::MAX,
            64,
            -64,
            0,
            0,
            400,
            -800,
            0,
            0,
            0,
            0,
            i16::MIN,
            0,
        ];
        let bars = Waveform::from_samples(&samples, 2).0;
        assert_eq!(bars[0], 18);
        assert_eq!(bars[1], 0);
        assert_eq!(bars[2], 0);
        assert!(bars[3] > 0 && bars[3] < bars[0]);
        assert_eq!(bars[6], 18);
        assert_eq!(
            Waveform::from_samples(&[0, i16::MAX], 2).0,
            [0, 0, 0, 0, 0, 0, 18]
        );
    }
}
