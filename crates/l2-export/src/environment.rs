//! Numeric rows follow the existing Content schema. Keep source coordinates.
use super::package;
use l2_ue2::environment::{Light, check_sky, lights};
use l2_world::terrain::layers::START_REGIONS;
use std::io::{self, Error, Read, Write};

fn row(light: &Light) -> io::Result<String> {
    let [x, y, z] = light.location;
    if light.location.iter().any(|v| v.abs() > 10_000_000.)
        || !(0.0..=4096.).contains(&light.radius)
        || !(0.0..=100000.).contains(&light.brightness)
    {
        return Err(Error::other("light outside supported range"));
    }
    Ok(format!(
        "{x} {y} {z} {} {} {} {} {} {} {} {}",
        light.radius,
        light.brightness,
        light.hue,
        light.saturation,
        light.kind,
        light.zone,
        light.ambient,
        u8::from(light.corona)
    ))
}

pub fn export(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let sky = package(&mut input)?;
    let maps = START_REGIONS
        .iter()
        .map(|_| package(&mut input))
        .collect::<io::Result<Vec<_>>>()?;
    if input.read(&mut [0])? != 0 {
        return Err(Error::other("invalid environment input"));
    }
    write_environment(&sky, &maps, &mut output)
}

pub(crate) fn write_environment(
    sky: &[u8],
    levels: &[Vec<u8>],
    mut output: impl Write,
) -> io::Result<()> {
    check_sky(sky).map_err(Error::other)?;
    if levels.len() != START_REGIONS.len() {
        return Err(Error::other("invalid region count"));
    }
    let mut maps = Vec::new();
    let mut rows = Vec::new();
    for (tile, map) in START_REGIONS.into_iter().zip(levels) {
        maps.push(format!("\"{}_{}\"", tile[0], tile[1]));
        let sources = lights(map, Some(tile.map(|v| v as u32))).map_err(Error::other)?;
        for light in sources {
            rows.push(format!("\"{}\"", row(&light)?));
        }
    }
    if rows.is_empty() || rows.len() > 4096 {
        return Err(Error::other("invalid environment input"));
    }
    writeln!(
        output,
        "{{\"schema\":1,\"maps\":[{}],\"rows\":[{}]}}",
        maps.join(","),
        rows.join(",")
    )
}

// Return positive export references so BSP inspection can reuse its package names.
pub fn lamps(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let map = package(&mut input)?;
    if input.read(&mut [0])? != 0 {
        return Err(Error::other("trailing Level bytes"));
    }
    let mut rows = Vec::new();
    for light in lights(&map, None).map_err(Error::other)? {
        rows.push(format!("[{},\"{}\"]", light.reference, row(&light)?));
    }
    writeln!(output, "[{}]", rows.join(","))
}

#[test]
fn numeric_rows_preserve_coordinates_and_flags() {
    let mut lamp = Light {
        reference: 7,
        location: [-80553.328125, 150809.515625, -2878.943115234375],
        radius: 50.,
        brightness: 150.,
        hue: 26,
        saturation: 153,
        kind: 0,
        zone: 13,
        ambient: 80,
        corona: true,
    };
    assert_eq!(
        row(&lamp).unwrap(),
        "-80553.328125 150809.515625 -2878.943115234375 50 150 26 153 0 13 80 1"
    );
    lamp.radius = -1.;
    assert!(row(&lamp).is_err());
}
