use super::*;
const HALL: &str = "20,-29.7,33.77,1,-0.02,0";
fn ready(stats: &V, pose: &str, settings: &str) -> R<bool> {
    if !stats["error"].is_null() {
        return Err(stats["error"].to_string().into());
    }
    let world = stats["world-status"].as_str().unwrap_or("");
    let loaded = world
        .split_once("объектов ")
        .and_then(|(_, v)| v.split_once('/'))
        .is_some_and(|(a, b)| {
            a.parse::<usize>().is_ok_and(|n| n > 0)
                && a == b.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("")
        });
    let p = stats["metrics"]
        .as_str()
        .unwrap_or("")
        .split('|')
        .nth(5)
        .unwrap_or("")
        .split(',')
        .collect::<Vec<_>>();
    Ok(loaded
        && world.ends_with("ошибок 0")
        && stats["environment"] == settings
        && p.len() == 3
        && p.iter().zip(pose.split(',')).all(|(a, b)| {
            (a.trim().parse::<f64>().unwrap_or(f64::NAN) - b.parse::<f64>().unwrap_or(f64::NAN))
                .abs()
                < 0.1
        }))
}
fn summary(times: &V) -> R<V> {
    let t = times
        .as_array()
        .ok_or("times")?
        .iter()
        .map(|v| v.as_f64().ok_or("timestamp"))
        .collect::<Result<Vec<_>, _>>()?;
    if t.len() < 3 || t.last() == t.first() {
        return Err("too few frames".into());
    }
    let mut dt = t.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
    dt.sort_by(f64::total_cmp);
    if dt[0] < 0. {
        return Err("frame order".into());
    }
    let n = dt.len();
    let round = |v: f64| (v * 100.).round() / 100.;
    Ok(
        json!({"intervals":n,"fps":round(1000.*n as f64/(t[n]-t[0])),"p50ms":round(dt[n/2]),"p95ms":round(dt[n*95/100])}),
    )
}
fn command(c: &mut Chrome, s: String) -> R<()> {
    c.eval(&format!("l2EditorCommands.push({})", json!(s)))?;
    Ok(())
}
pub(super) fn run(c: &mut Chrome, seconds: u16) -> R<()> {
    let version = c.send("Browser.getVersion", json!({}))?;
    println!(
        "{}",
        json!({"product":version["product"],"seconds":seconds})
    );
    c.ready(
        false,
        "window.l2Frames?.count > 30 && !!window.l2EditorCommands",
    )?;
    command(c, format!("bsp-view:{HALL}"))?;
    wait(13000);
    for (point, pose, lighting) in [
        ("hall", HALL, "1,0,1"),
        ("hall-no-lamp-shadows", HALL, "1,0,0"),
        ("hall-no-lamps", HALL, "0,0,0"),
        ("hall-repeat", HALL, "1,0,1"),
        ("door", "10.6,-29.7,33.77,1,-0.02,0", "1,0,1"),
        ("side", "23,-29.7,33.77,0,-0.02,1", "1,0,1"),
        ("street", "5,-29.7,33.77,-1,-0.02,0", "1,0,1"),
    ] {
        let settings = format!("13,10000,300,1,0.75,1,650,{lighting}");
        if pose != HALL {
            command(c, format!("bsp-view:{pose}"))?
        }
        command(c, format!("environment:{settings}"))?;
        wait(1500);
        for i in 0..=60 {
            let stats = c.eval("l2Frames")?;
            if ready(&stats, pose, &settings)? {
                break;
            }
            if i == 60 {
                return Err(format!("Сцена не готова {stats}").into());
            }
            wait(500);
        }
        let world = c.eval("l2Frames.times=[]; l2Frames['world-status']")?;
        wait(seconds as u64 * 1000);
        let stats=c.eval("(()=>{const c=document.querySelector('#scene-canvas');const s={...l2Frames,size:[c.width,c.height]};l2Frames.times=null;return s})()")?;
        if !ready(&stats, pose, &settings)? || stats["world-status"] != world {
            return Err(format!("Проверьте загрузку сцены и камеру в точке {point}").into());
        }
        let mut row = summary(&stats["times"])?;
        row["point"] = json!(point);
        row["lighting"] = json!(lighting);
        row["size"] = stats["size"].clone();
        row["world"] = world;
        println!("{row}");
    }
    let shader = fs::read_to_string("assets/shaders/world_light.wgsl")?;
    let start = shader
        .find("fn lamp_visibility(")
        .ok_or("lamp_visibility")?;
    let end = shader[start..].find("\n}").ok_or("shader end")? + start + 2;
    let check = include_str!("../../../../../../scripts/check-lamp-shadows.mjs")
        .split_once("export ")
        .ok_or("lamp probe")?
        .1;
    let value = c.eval(&format!("({check})({})", json!(&shader[start..end])))?;
    println!("{}", json!({"lampVisibility":value}));
    Ok(())
}
#[test]
fn frames_and_readiness() {
    let s = json!({"world-status":"Чанков 9 · объектов 1265/1265 · моделей 258 · ошибок 0","metrics":"60.1|16.64|32|32|false|20.0, -29.7, 33.8|outside / hole","environment":"ok"});
    assert!(ready(&s, HALL, "ok").unwrap());
    assert!(!ready(&s, HALL, "different").unwrap());
    assert_eq!(
        summary(&json!([0, 10, 30, 60])).unwrap(),
        json!({"fps":50.0,"intervals":3,"p50ms":20.0,"p95ms":30.0})
    );
    assert!(summary(&json!([0, 10, 2])).is_err());
}
