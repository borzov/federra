use super::*;

pub(super) async fn run_qr(
    request: &VerificationRequest,
    id: &str,
    mode: CheckMode,
    tx: &watch::Sender<CheckState>,
    mut rx: mpsc::Receiver<Input>,
) -> matrix_sdk::Result<CheckState> {
    let mut accepted = false;
    let mut scanned = false;
    let mut flow = if mode == CheckMode::ShowQr {
        let Some(qr) = request.generate_qr_code().await? else {
            request.cancel().await?;
            return Ok(CheckState::Failed);
        };
        let Ok(code) = qr.to_qr_code() else {
            qr.cancel().await?;
            return Ok(CheckState::Failed);
        };
        tx.send_replace(CheckState::Qr {
            width: code.width() as u32,
            modules: code.to_colors().iter().map(|c| c.select(1, 0)).collect(),
        });
        Some(qr)
    } else {
        tx.send_replace(CheckState::Scan);
        None
    };
    loop {
        if request.is_cancelled() {
            return Ok(CheckState::Cancelled);
        }
        if let Some(qr) = &flow {
            if qr.other_device().device_id().as_str() != id || !qr.is_self_verification() {
                qr.cancel().await?;
                return Ok(CheckState::Cancelled);
            }
            match qr.state() {
                QrVerificationState::Scanned if !scanned => {
                    scanned = true;
                    tx.send_replace(CheckState::Scanned);
                }
                QrVerificationState::Done { .. } if accepted => return Ok(CheckState::Done),
                QrVerificationState::Cancelled(_) => return Ok(CheckState::Cancelled),
                _ => {}
            }
        }
        let Ok(input) = tokio::time::timeout(Duration::from_millis(250), rx.recv()).await else {
            continue;
        };
        match (input, &flow) {
            (Some(Input::Code(code)), None) if mode == CheckMode::ScanQr => {
                flow = request.scan_qr_code(*code).await?;
                if flow.is_none() {
                    request.cancel().await?;
                    return Ok(CheckState::Failed);
                }
            }
            (Some(Input::Answer(CheckAnswer::Match)), Some(qr)) if scanned && !accepted => {
                qr.confirm().await?;
            }
            _ => {
                request.cancel().await?;
                return Ok(CheckState::Cancelled);
            }
        }
        accepted = true;
        tx.send_replace(CheckState::Confirmed);
    }
}
// Vision includes the QR segment header. Matrix SDK emits one byte segment in
// a version 7 symbol: four mode bits, eight length bits, bytes, four zero bits.
pub(super) fn vision_bytes(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.first()? >> 4 != 4 {
        return None;
    }
    let count = usize::from(raw[0] << 4 | raw.get(1)? >> 4);
    let segment = raw.get(1..count + 2)?;
    if count == 0 || segment.last()? & 15 != 0 {
        return None;
    }
    Some(segment.windows(2).map(|p| p[0] << 4 | p[1] >> 4).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vision_byte_segment_preserves_binary_and_rejects_bad_headers() {
        // QR byte mode, 3 bytes (00 FF 41), terminator and padding.
        let encoded = [0x40, 0x30, 0x0f, 0xf4, 0x10, 0xec];
        assert_eq!(vision_bytes(&encoded), Some(vec![0, 255, 65]));
        for len in 0..5 {
            assert!(vision_bytes(&encoded[..len]).is_none());
        }
        assert!(vision_bytes(&[0x20, 0x10, 0xf0]).is_none());
        assert!(vision_bytes(&[0x40, 0x10, 0xf4]).is_none());
    }
}
