//! Resolve dynamic nodes before packing the render graph into MAT1.
use super::*;
use std::f64::consts::TAU;
fn number(v: &V) -> R<f64> {
    v.as_f64().ok_or_else(invalid)
}
fn flag(v: &V) -> bool {
    v == true || v.as_f64().is_some_and(|x| x != 0.)
}
pub(super) fn sequence(node: &mut V, frame: usize) -> R<V> {
    let v = &node["values"];
    let mut steps = vec![];
    for (i, id) in list(&node["inputs"])?.iter().enumerate() {
        if !id.is_null() {
            steps.push((id, number(&v[1 + 2 * i])?, flag(&v[2 + 2 * i])))
        }
    }
    let total = steps.iter().map(|x| x.1).sum::<f64>();
    if total <= 0. {
        return Err(Error::other(
            "MaterialSequence · нет длительности, требуется событие",
        ));
    }
    let intervals = (total * 15.).round().clamp(2., 63.);
    let fps = intervals / total;
    if !(0.01..=240.).contains(&fps) {
        return Err(Error::other("MaterialSequence · длительность вне профиля"));
    }
    let looping = flag(&v[0]);
    let mut t = frame as f64 / fps;
    let mut last = if flag(&v[0]) {
        steps.last()
    } else {
        steps.first()
    }
    .ok_or_else(invalid)?
    .0;
    let mut mix = None;
    for (id, time, fade) in steps {
        if t < time && (frame as f64) < intervals {
            mix = Some((id, if fade { t / time } else { 1. }));
            break;
        }
        last = id;
        t -= time;
    }
    let (target, weight) = mix.unwrap_or((last, 1.));
    let inputs = json!([last, target, null]);
    node["type"] = json!("mix");
    node["inputs"] = inputs;
    node["values"] = json!([weight]);
    Ok(
        json!({"count":intervals as usize+usize::from(!looping),"fps":fps,"loopStart":if looping{0}else{-1}}),
    )
}
pub(super) fn sample(node: &V, frame: usize) -> R<V> {
    let seconds = frame as f64 / number(&node["fps"])?;
    let [mut su, mut sv, mut u, mut v, mut deg] = list(&node["values"])?
        .iter()
        .take(5)
        .map(number)
        .collect::<R<Vec<_>>>()?
        .try_into()
        .map_err(|_| invalid())?;
    for op in list(&node["transforms"])?.iter().rev() {
        let kind = text(&op["type"])?;
        let a = |i: usize| number(&op["values"][i]);
        match kind {
            "pan" => {
                u += su * a(0)? * seconds;
                v += sv * a(1)? * seconds
            }
            "scale" => {
                u += su * a(2)?;
                v += sv * a(3)?;
                su *= a(0)?;
                sv *= a(1)?
            }
            "oscillate" | "wave" => {
                let k = if kind == "wave" { 2 } else { 0 };
                for i in 0..2 {
                    let mode = if k == 2 { a(i)? } else { 0. };
                    let d = a(k + 2 + i)? * (TAU * (seconds * a(k + i)? + a(k + 4 + i)?)).sin();
                    let scale = if mode == 2. { d.abs() } else { d };
                    let delta = if mode != 0. {
                        (0.5 - a(8 + i)?) * scale
                    } else {
                        d
                    };
                    let (offset, factor) = if i == 0 {
                        (&mut u, &mut su)
                    } else {
                        (&mut v, &mut sv)
                    };
                    *offset += *factor * delta;
                    if mode != 0. {
                        *factor *= 1. + scale
                    }
                }
            }
            "rotate" | "spin" => {
                if su != sv {
                    return Err(Error::other(
                        "Вложенный поворот требует равномерного масштаба",
                    ));
                }
                let (turn, x, y) = if kind == "rotate" {
                    (a(0)? * seconds, 0., 0.)
                } else {
                    let turn = if a(0)? == 1. {
                        a(1)? * seconds
                    } else if a(0)? == 2. {
                        a(1)? + a(5)? * (TAU * (a(4)? * seconds + a(6)?)).sin()
                    } else {
                        a(1)?
                    };
                    (turn, a(7)? - 0.5, a(8)? - 0.5)
                };
                let angle = TAU * turn;
                u += su * (x * (1. - angle.cos()) + y * angle.sin());
                v += sv * (y * (1. - angle.cos()) - x * angle.sin());
                deg += angle * 360. / TAU;
            }
            _ => return Err(invalid()),
        }
    }
    if su.abs().max(sv.abs()) > 360. {
        return Err(Error::other("Масштаб UV вне профиля"));
    }
    Ok(json!([su, sv, u % 1., v % 1., deg % 360.]))
}
pub(super) fn encode(q: &V) -> R<V> {
    let frame = q[3].as_u64().ok_or_else(invalid)? as usize;
    let mut nodes = q[2].clone();
    let mut images = Vec::new();
    for n in nodes.as_array_mut().ok_or_else(invalid)? {
        match text(&n["type"])? {
            "animated" | "waveFrames" => {
                n["values"] = if n["type"] == "animated" {
                    json!(list(&n["values"])?.get(..5).ok_or_else(invalid)?)
                } else {
                    n["uvFrames"][frame].clone()
                };
                n["type"] = json!("texture");
                n["image"] = n["frames"][frame].clone();
            }
            "sampleUV" => {
                n["values"] = sample(n, frame)?;
                n["type"] = json!("texture")
            }
            "fire" => {
                let phase = n["phase"].as_f64().unwrap_or(frame as f64 / 16.);
                n["values"]
                    .as_array_mut()
                    .ok_or_else(invalid)?
                    .insert(0, json!(phase))
            }
            "sequence" => {
                sequence(n, frame)?;
            }
            _ => {}
        }
        images.push(if n["type"] == "texture" {
            json!(text(&n["image"])?)
        } else {
            V::Null
        });
    }
    Ok(json!({"packets":packet::encode(&q[1],&nodes)?,"images":images}))
}
#[test]
fn fade_and_uv() {
    let mut n = json!({"inputs":["a","b"],"values":[0,1,0,1,1]});
    sequence(&mut n, 18).unwrap();
    assert_eq!(n["inputs"], json!(["a", "b", null]));
    assert!((n["values"][0].as_f64().unwrap() - 0.2).abs() < 1e-10);
    assert_eq!(
        sample(
            &json!({"fps":4,"values":[1,1,0,0,0],"transforms":[{"type":"pan","values":[1,-1]}]}),
            5
        )
        .unwrap(),
        json!([1., 1., 0.25, -0.25, 0.])
    );
}
