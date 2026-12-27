use super::fixtures::*;
use paida_generation::flow::{
    validate_reference_audio as audio, validate_reference_image as image,
    validate_reference_video as video,
};

#[test]
fn h3_requires_visual_track_only_and_a_known_timing() {
    let normal = mp4(24, 2, false);
    video(&normal, true).unwrap();
    video(&mp4(24, 15, false), true).unwrap();
    video(&mp4(30, 1, false), false).unwrap();
    assert!(video(&mp4(24, 2, true), false).is_err());
    for (rate, seconds) in [(12, 2), (25, 3), (30, 2), (24, 1), (24, 16)] {
        assert!(video(&mp4(rate, seconds, false), true).is_err());
    }
    for end in 0..normal.len() {
        assert!(video(&normal[..end], true).is_err());
    }
    let mut bad = normal.clone();
    bad[..4].copy_from_slice(&1u32.to_be_bytes());
    bad[8..16].fill(255);
    assert!(video(&bad, false).is_err());
    let mut bad = normal;
    let index = bad.windows(4).position(|w| w == b"vide").unwrap();
    bad[index..index + 4].copy_from_slice(b"soun");
    assert!(video(&bad, true).is_err());
}

#[test]
fn only_pcm_wav_data_passes() {
    let bytes = wav();
    audio(&bytes).unwrap();
    for end in 0..bytes.len() {
        assert!(audio(&bytes[..end]).is_err());
    }
    for index in [0, 4, 8, 12, 16, 20, 22, 24, 28, 32, 34, 36, 40] {
        let mut wrong = bytes.clone();
        wrong[index] ^= 255;
        assert!(audio(&wrong).is_err(), "{index}");
    }
}

#[test]
fn image_checks_reject_mislabeled_or_oversized_media() {
    let bytes = png();
    image(&bytes).unwrap();
    for end in 0..bytes.len() {
        assert!(image(&bytes[..end]).is_err());
    }
    let mut wrong = bytes.clone();
    wrong[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(image(&wrong).is_err());
    assert!(image(&[0xff, 0xd8, 0xff, 0xff, 0xd9]).is_err());
    assert!(image(&wav()).is_err());
    assert!(image(&mp4(24, 3, false)).is_err());
    assert!(video(&bytes, false).is_err());
    assert!(audio(&bytes).is_err());
}
