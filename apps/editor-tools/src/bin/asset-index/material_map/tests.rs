use super::*;

fn encode(header: &[u32], data: &[u8]) -> Vec<u8> {
    let mut msg: Vec<u8> = header.iter().flat_map(|n| n.to_le_bytes()).collect();
    msg.extend(data);
    l2_textures::stream::process(&msg).unwrap()
}

#[test]
fn clamped_mask_centers_and_authored_levels() {
    let pixels = [0, 0, 0, 0, 255, 255, 255, 255].repeat(2);
    let mut mask = vec![];
    for n in [2u32, 2, 1] {
        mask.extend(n.to_le_bytes())
    }
    mask.extend(&pixels);
    let result = encode(&[3, 4, 4, 1, 1, 0], &mask);
    assert_eq!(
        [result[0], result[4], result[8], result[12]],
        [0, 64, 191, 255]
    );
    assert_eq!(&result[80..], [128, 0, 0, 0]);
    assert_eq!(
        &encode(&[1, 2, 2, 1, 1, 0], &pixels)[16..],
        [188, 188, 188, 128]
    );
    mask[8] = 2;
    mask.extend([1, 2, 3, 4]);
    assert_eq!(&encode(&[3, 2, 2, 1, 1, 0], &mask)[16..], [4, 0, 0, 0]);
    assert_eq!(
        &encode(&[1, 2, 2, 2, 1, 0], &mask[12..])[16..],
        [1, 2, 3, 4]
    );
}

#[test]
fn rectangular_chain() {
    for (w, h) in [(4, 2), (2, 4)] {
        let file = encode(&[0, w, h, 1, 1, 0], &[127; 32]);
        assert_eq!(
            [20, 24, 32, 40].map(|i| u32::from_le_bytes(file[i..i + 4].try_into().unwrap())),
            [w, h, 0, 3]
        );
        assert_eq!(
            [96, 120, 144].map(|i| u64::from_le_bytes(file[i..i + 8].try_into().unwrap())),
            [32, 8, 4]
        );
        assert_eq!(&encode(&[1, w, h, 1, 1, 0], &[127; 32])[40..], [127; 4]);
    }
}

fn sample(n: u32) -> Vec<u8> {
    (0..n)
        .map(|i| (i.wrapping_mul(i).wrapping_add(17 * i + 13)) as u8)
        .collect()
}

#[test]
fn reference_stream_e93f423() {
    let mut bytes = vec![];
    for (w, h) in [(1u32, 1u32), (2, 4), (256, 128), (128, 256), (512, 512)] {
        let pixels = sample(w * h * 4);
        bytes.extend(encode(&[0, w, h, 1, 1, 0], &pixels));
        bytes.extend(encode(&[0, w, h, 1, 1, 2], &sample(w * h * 2)));
        let chain = encode(&[1, w, h, 1, 1, 0], &pixels);
        bytes.extend(encode(
            &[0, w, h, w.max(h).ilog2() + 1, 2, 16],
            &chain.repeat(2),
        ));
        bytes.extend(chain);
    }
    bytes.extend(encode(&[0, 3, 5, 1, 1, 1], &sample(60)));
    let mut masks = vec![];
    for side in [4u32, 16] {
        for n in [side, side, 1] {
            masks.extend(n.to_le_bytes())
        }
        masks.extend(sample(side * side * 4));
    }
    bytes.extend(encode(&[3, 16, 16, 2, 1, 0], &masks));
    assert_eq!(
        l2_assets::hash(&bytes).unwrap(),
        "0ddc51a3421da3e9e5d30be0802f42926f24e6ce37e996ac187ec857147c1632"
    );
}

fn packet(tag: &[u8; 4], side: u32, data: &[u8]) -> Vec<u8> {
    let mut frame = ((8 + data.len()) as u32).to_le_bytes().to_vec();
    frame.extend(tag);
    frame.extend(side.to_le_bytes());
    frame.extend(data);
    frame
}

fn run(input: &[u8]) -> Vec<u8> {
    let mut bytes = vec![];
    process(input, &mut bytes).unwrap();
    assert_eq!(word(&bytes[..4]), bytes.len() - 4);
    bytes.split_off(4)
}

fn random_pixels(size: u32, seed: &mut u32) -> Vec<u8> {
    (0..size)
        .map(|_| {
            *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (*seed >> 24) as u8
        })
        .collect()
}

#[test]
fn compression_boundaries_and_authored_mips() {
    let mut seed = 42;
    for w in [2, 8, 64, 256, 1024] {
        let mut pixels = random_pixels(w * w * 4, &mut seed);
        let mip = random_pixels(w * w, &mut seed);
        let tail = run(&packet(b"MIP1", w / 2, &mip));
        assert!(tail.starts_with(&mip));
        pixels.extend(&mip);
        let mut complete = pixels.clone();
        complete.extend(&tail[mip.len()..]);
        assert_eq!(
            encode(&[0, w, w, 2, 1, 0], &pixels),
            encode(&[0, w, w, w.ilog2() + 1, 1, 0], &complete)
        );
    }
    for w in [128, 512, 1024] {
        let pixels = random_pixels(w * w * 4, &mut 43);
        for count in [1u32, 2] {
            let mut msg = packet(b"KTX1", w, &[count.to_le_bytes(), [0; 4]].concat());
            msg.extend(packet(b"MIP1", w, &pixels).repeat(count as usize));
            let mut actual = run(&msg);
            assert_eq!(actual.pop(), Some(1));
            let expected = if count == 1 {
                encode(&[0, w, w, 1, 1, 0], &pixels)
            } else {
                let chain = encode(&[1, w, w, 1, 1, 0], &pixels);
                encode(&[0, w, w, w.ilog2() + 1, 2, 16], &chain.repeat(2))
            };
            assert!(actual == expected);
        }
    }
}

#[test]
fn authored_alpha_policy() {
    for first in [0, 1] {
        let mut msg = packet(b"KTX1", 2, &[2, 0, 0, 0, first, 0, 0, 0]);
        let mut data = vec![];
        for alpha in [255, 64] {
            let mut frame = vec![alpha; 16];
            frame.extend([88; 4]);
            msg.extend(packet(b"RAW1", 2, &frame));
            data.extend(frame);
        }
        let mut actual = run(&msg);
        assert_eq!(actual.pop(), Some(1 - first));
        assert_eq!(actual, encode(&[0, 2, 2, 2, 2, 16], &data));
        msg.pop();
        assert!(process(&msg[..], io::sink()).is_err());
    }
}

#[test]
fn repeat_graph_after_invalid_job() {
    assert!(process(&packet(b"BAD!", 0, &[])[..], io::sink()).is_err());
    let mut input = vec![];
    let mut expected = vec![];
    for w in [128, 256, 128] {
        let mut graph = vec![0; 68];
        graph[0] = 2;
        graph[4..8].copy_from_slice(&[0, 255, 255, 255]);
        graph[28..32].copy_from_slice(&[51, 0, 204, 32]);
        graph[36..40].copy_from_slice(&[7, 0, 255, 255]);
        let frame = packet(b"MAT1", w, &graph);
        let pixels = render(&frame[4..]).unwrap();
        let levels = encode(&[1, w, w, 1, 1, 0], &pixels);
        expected.extend((levels.len() as u32).to_le_bytes());
        expected.extend(levels);
        input.extend(frame);
    }
    let mut out = vec![];
    process(&input[..], &mut out).unwrap();
    assert!(out == expected);
}

#[test]
fn sky_layers() {
    let mut msg = packet(b"KTX1", 512, &[4, 0, 0, 0, 0, 0, 0, 0]);
    let mut data = vec![];
    for (i, v) in [13u8, 57, 101, 207].into_iter().enumerate() {
        let mut pixels = vec![v; 512 * 512 * 4];
        for (j, p) in pixels.chunks_exact_mut(4).enumerate() {
            p[0] = v.wrapping_add((j * (i + 1)) as u8)
        }
        msg.extend(packet(b"MIP1", 512, &pixels));
        data.extend(encode(&[1, 512, 512, 1, 1, 0], &pixels));
    }
    let mut actual = run(&msg);
    actual.pop();
    assert!(actual == encode(&[0, 512, 512, 10, 4, 16], &data));
    msg[8..12].copy_from_slice(&256u32.to_le_bytes());
    assert!(process(&msg[..], io::sink()).is_err());
}
