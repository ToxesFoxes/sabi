//! Файл `.vac`: какой `.x` взять и к какой кости его приставить.

use std::path::{Path, PathBuf};

use glam::Vec3;

use crate::project::{Id, Project};
use crate::{BoneRef, Target};

#[derive(Clone, Debug, PartialEq)]
pub struct Vac {
    pub name: String,
    pub file: PathBuf,
    pub scale: f32,
    pub position: Vec3,
    /// Радианы.
    pub rotation: Vec3,
    pub bone: String,
}

impl Vac {
    pub fn is(path: &Path) -> bool {
        path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vac"))
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        Self::parse(&mmd_format::text::decode_any(&data), path.parent().unwrap_or(Path::new(""))).ok_or_else(|| "не файл .vac".into())
    }

    /// Шесть строк подряд; дальше в файле идут пояснения.
    fn parse(text: &str, folder: &Path) -> Option<Self> {
        let mut lines = text.lines().map(str::trim);
        let (name, file) = (lines.next()?, lines.next().filter(|f| !f.is_empty())?);
        let scale = lines.next()?.parse().ok()?;
        let mut three = || {
            let mut parts = lines.next()?.split(',').map(|n| n.trim().parse::<f32>().ok());
            Some(Vec3::new(parts.next()??, parts.next()??, parts.next()??))
        };
        let (position, rotation) = (three()?, three()?);
        let bone = lines.next().unwrap_or_default().to_owned();
        Some(Self { name: name.to_owned(), file: folder.join(file.replace('\\', "/")), scale, position, rotation, bone })
    }
}

impl Project {
    /// Поставить аксессуар, как велит `.vac`: на кость выбранной модели, а без неё — первой, где такая кость есть.
    pub fn place_accessory(&mut self, id: Id, vac: &Vac, target: Target) {
        let chosen = |m: &&crate::Model| target == Target::Model(m.id);
        let mut models = self.models.iter().filter(chosen).chain(self.models.iter().filter(|m| !chosen(m)));
        let parent = models.find_map(|m| Some(BoneRef { model: m.id, bone: m.asset.bone(&vac.bone)? }));
        let Some(a) = self.accessories.iter_mut().find(|a| a.id == id) else { return };
        if !vac.name.is_empty() {
            a.name.clone_from(&vac.name);
        }
        a.now = crate::PlaceValue { parent, position: vac.position, rotation: vac.rotation, scale: vac.scale, ..a.now };
        a.track.set(0, a.now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_lines_are_read_and_the_rest_is_a_comment() {
        let text = "ネギ\r\nsub\\negi.x\r\n1.5\r\n0.5,-1.0,0.0\r\n0.0, 0.0, 3.14\r\n左手首\r\n\r\n// 1,2\r\n";
        let vac = Vac::parse(text, Path::new("dir")).unwrap();
        assert_eq!((vac.name.as_str(), vac.bone.as_str(), vac.scale), ("ネギ", "左手首", 1.5));
        assert_eq!(vac.file, Path::new("dir").join("sub/negi.x"));
        assert_eq!((vac.position, vac.rotation), (Vec3::new(0.5, -1.0, 0.0), Vec3::new(0.0, 0.0, 3.14)));
        assert!(Vac::parse("ネギ\nnegi.x\nмного", Path::new("")).is_none());
    }
}
