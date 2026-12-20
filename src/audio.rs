//! In-memory voice conversion for native playback.
use crate::ChatError;

pub fn decode_opus(bytes: &[u8]) -> Option<Vec<i16>> {
    // One mapping-family-zero voice stream. Granule positions count 48 kHz samples.
    let mut reader = ogg::PacketReader::new(std::io::Cursor::new(bytes));
    let header = reader.read_packet_expected().ok()?;
    let serial = header.stream_serial();
    let data = &header.data;
    if !header.first_in_stream()
        || data.len() != 19
        || !data.starts_with(b"OpusHead\x01")
        || !matches!(data[9], 1 | 2)
        || data[16..19] != [0, 0, 0]
    {
        return None;
    }
    let skip = u16::from_le_bytes([data[10], data[11]]) as usize;
    let tags = reader.read_packet_expected().ok()?;
    if tags.stream_serial() != serial || !tags.data.starts_with(b"OpusTags") {
        return None;
    }
    let mut decoder = opus_decoder::OpusDecoder::new(48000, 1).ok()?;
    let mut frame = vec![0; decoder.max_frame_size_per_channel()];
    let mut samples = Vec::new();
    loop {
        let packet = reader.read_packet_expected().ok()?;
        if packet.stream_serial() != serial
            || packet.first_in_stream()
            || packet.data.is_empty()
            || packet.data.len() > 65536
        {
            return None;
        }
        let n = decoder.decode(&packet.data, &mut frame, false).ok()?;
        if n == 0 || samples.len() + n > 48000 * 301 {
            return None;
        }
        samples.extend_from_slice(frame.get(..n)?);
        if packet.last_in_stream() {
            let end = usize::try_from(packet.absgp_page()).ok()?;
            if end <= skip || end > samples.len() || end < samples.len() - n {
                return None;
            }
            samples.truncate(end);
            samples.drain(..skip);
            return Some(samples);
        }
    }
}

pub fn encode_wav(samples: &[i16], rate: u32) -> Result<Vec<u8>, ChatError> {
    if !(8000..=192000).contains(&rate) || samples.is_empty() || samples.len() > rate as usize * 301
    {
        return Err(ChatError::Attachment);
    }
    let mut wav = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut wav, spec).map_err(|_| ChatError::Attachment)?;
    for s in samples {
        writer.write_sample(*s).map_err(|_| ChatError::Attachment)?;
    }
    writer.finalize().map_err(|_| ChatError::Attachment)?;

    Ok(wav.into_inner())
}

#[uniffi::export]
pub fn opus_to_wav(data: Vec<u8>) -> Result<Vec<u8>, ChatError> {
    let samples = decode_opus(&data).ok_or(ChatError::Attachment)?;
    encode_wav(&samples, 48000)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_voice_conversion_keeps_duration_and_rejects_non_audio() {
        let data = include_bytes!("../tests/fixtures/tone.ogg");
        let bytes = opus_to_wav(data.to_vec()).unwrap();
        let wav = hound::WavReader::new(bytes.as_slice()).unwrap();
        assert_eq!(
            (wav.spec().sample_rate, wav.spec().channels, wav.duration()),
            (48000, 1, 4800)
        );
        assert!(opus_to_wav(b"OggS".to_vec()).is_err());
        assert!(encode_wav(&[1], 0).is_err());
    }
}
