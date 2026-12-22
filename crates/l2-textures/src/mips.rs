use std::sync::LazyLock;

static LINEAR: LazyLock<[f64; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
});

fn srgb(v: f64) -> u8 {
    let value = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (255.0 * value).round() as u8
}

/// Append only the missing levels of a square material map, largest first.
/// RGB is averaged in linear space. Alpha follows the original RGBA8 rounding order.
pub fn pyramid(pixels: Vec<u8>, side: usize) -> Result<Vec<u8>, &'static str> {
    if !side.is_power_of_two() || side > 1024 || pixels.len() != side * side * 4 {
        return Err("invalid material level");
    }
    Ok(complete(pixels, side, side))
}

pub(crate) fn complete(mut pixels: Vec<u8>, mut w: usize, mut h: usize) -> Vec<u8> {
    let lut = &*LINEAR;
    let mut start = 0;
    pixels.reserve(pixels.len() / 3);
    while w > 1 || h > 1 {
        let stride = 4 * w;
        let dx = if w > 1 { 4 } else { 0 };
        let dy = if h > 1 { stride } else { 0 };
        let next = pixels.len();
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        for y in 0..h {
            for x in 0..w {
                let first = start + 2 * y * stride + 8 * x;
                for c in 0..4 {
                    let mut sum = 0.0;
                    for offset in [0, dx, dy, dy + dx] {
                        let v = pixels[first + offset + c];
                        sum += if c == 3 {
                            f64::from(v) / 255.0
                        } else {
                            lut[usize::from(v)]
                        };
                    }
                    pixels.push(if c == 3 {
                        (255.0 * (sum / 4.0)).round() as u8
                    } else {
                        srgb(sum / 4.0)
                    });
                }
            }
        }
        start = next;
    }
    pixels
}

#[test]
fn preserves_source_and_filters_color_separately_from_alpha() {
    let input = [[0u8; 4], [255; 4]].concat().repeat(2);
    let out = pyramid(input.clone(), 2).unwrap();
    assert_eq!(&out[..16], input);
    assert_eq!(&out[16..], &[188, 188, 188, 128]);
    assert_eq!(pyramid(vec![1; 4], 1).unwrap(), [1; 4]);
    assert!(pyramid(vec![0; 36], 3).is_err());
    assert!(pyramid(vec![0; 15], 2).is_err());
}
