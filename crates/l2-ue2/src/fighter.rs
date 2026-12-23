//! Bounded 132/40 skeletal data. Layouts are limited to the audited Fighter package.
use super::{Package, Reader, Result, actor, parse};
mod mesh;
mod motion;
pub use mesh::{Header, Level, Part, Vertex};
pub use motion::{Animation, Clip, Motion, Track};
#[derive(Clone)]
pub struct Bone {
    pub name: String,
    pub parent: usize,
    pub pose: [f64; 7],
}
pub struct Fighter<'a> {
    data: &'a [u8],
    pkg: Package,
    meshes: Vec<usize>,
    animations: Vec<usize>,
}
fn check(ok: bool, reason: &'static str) -> Result<()> {
    ok.then_some(()).ok_or(reason)
}
impl<'a> Fighter<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        let pkg = parse(data)?;
        check(
            pkg.version == 132 | (40 << 16),
            "unsupported Fighter package",
        )?;
        let mut meshes = vec![];
        let mut animations = vec![];
        for (i, e) in pkg.exports.iter().enumerate() {
            if e.class == 0 {
                continue;
            }
            match pkg.path("", e.class)?.as_str() {
                "Engine.MeshAnimation" => animations.push(i),
                "Engine.SkeletalMesh" => meshes.push(i),
                _ => {}
            }
        }
        Ok(Self {
            data,
            pkg,
            meshes,
            animations,
        })
    }
    fn find(&self, list: &[usize], name: &str) -> Result<usize> {
        let mut ids = list
            .iter()
            .copied()
            .filter(|&i| self.pkg.names[self.pkg.exports[i].object.name] == name);
        let id = ids.next().ok_or("missing Fighter entry")?;
        check(ids.next().is_none(), "ambiguous Fighter entry")?;
        Ok(id)
    }
    fn reader(&self, id: usize) -> Result<Cursor<'_>> {
        let e = &self.pkg.exports[id];
        Ok(Cursor {
            r: Reader::new(actor::body(self.data, e)?),
            end: e.offset as usize + e.size as usize,
            names: &self.pkg.names,
        })
    }
    pub fn headers(&self) -> impl Iterator<Item = Result<Header>> + '_ {
        self.meshes
            .iter()
            .map(|&id| mesh::header(&mut self.reader(id)?))
    }
    pub fn part(&self, name: &str) -> Result<Part> {
        mesh::read(&mut self.reader(self.find(&self.meshes, name)?)?)
    }
    pub fn animation(&self, name: &str) -> Result<Animation> {
        let id = self.find(&self.animations, name)?;
        motion::read(&mut self.reader(id)?, (id + 1) as i32)
    }
    pub fn motion(&self, a: &Animation, index: usize) -> Result<Motion> {
        let clip = a.clips.get(index).ok_or("clip index")?;
        let data = self.data.get(clip.range.clone()).ok_or("motion extent")?;
        motion::tracks(
            &mut Cursor {
                r: Reader::new(data),
                end: clip.range.end,
                names: &self.pkg.names,
            },
            clip.frames,
            a.bones.len(),
        )
    }
}
struct Cursor<'a> {
    r: Reader<'a>,
    end: usize,
    names: &'a [String],
}
impl Cursor<'_> {
    fn pos(&self) -> usize {
        self.end - self.r.remaining()
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.r.take(n)?;
        Ok(())
    }
    fn int(&mut self) -> Result<i32> {
        Ok(self.r.word()? as i32)
    }
    fn word(&mut self) -> Result<usize> {
        Ok(u16::from_le_bytes(self.r.take(2)?.try_into().unwrap()) as usize)
    }
    fn float(&mut self) -> Result<f64> {
        let x = f32::from_bits(self.r.word()?);
        check(x.is_finite(), "nonfinite float")?;
        Ok(x.into())
    }
    fn vec<const N: usize>(&mut self) -> Result<[f64; N]> {
        let mut row = [0.; N];
        for x in &mut row {
            *x = self.float()?
        }
        Ok(row)
    }
    fn name(&mut self) -> Result<String> {
        let s = &self.names[self.r.id(self.names.len())?];
        check(!s.is_empty(), "empty name")?;
        Ok(s.clone())
    }
    fn count(&mut self, limit: usize) -> Result<usize> {
        let n = self.r.compact()? as usize;
        check(n <= limit, "invalid count")?;
        Ok(n)
    }
    fn array(&mut self, width: usize) -> Result<()> {
        let n = self.count(1_000_000)?;
        self.skip(n * width)
    }
    fn list<T>(
        &mut self,
        limit: usize,
        mut value: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        (0..self.count(limit)?).map(|_| value(self)).collect()
    }
    fn skeleton(&mut self, bind: bool) -> Result<Vec<Bone>> {
        let n = self.count(512)?;
        check(n > 0, "empty skeleton")?;
        let mut bones = vec![];
        for i in 0..n {
            let name = self.name()?;
            self.skip(4)?;
            let mut pose = [0.; 7];
            if bind {
                pose = self.vec()?;
                check((norm(&pose[..4]) - 1.).abs() < 0.001, "bind rotation")?;
                self.skip(20)?;
            }
            let parent = self.int()? as usize;
            check(parent < i.max(1), "bone parent")?;
            bones.push(Bone { name, parent, pose });
        }
        Ok(bones)
    }
}
pub fn norm(v: &[f64]) -> f64 {
    let max = v.iter().fold(0f64, |m, x| m.max(x.abs()));
    if max == 0. {
        return 0.;
    }
    let mut sum = 0.;
    let mut correction = 0.;
    for x in v {
        let y = x.abs() / max;
        let term = y * y - correction;
        let next = sum + term;
        correction = (next - sum) - term;
        sum = next;
    }
    sum.sqrt() * max
}
