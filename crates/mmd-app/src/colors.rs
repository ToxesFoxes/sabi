//! Цвета прежнего вида: те же места, что в файле `Data\color.txt` у MMD.

use std::path::Path;

use eframe::egui::Color32;

/// Переливающаяся панель: цвет сверху и снизу.
pub type Shade = (Color32, Color32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors([[u8; 3]; Colors::COUNT]);

/// Цвета MMD «из коробки», снятые с его окна.
const PLAIN: [[u8; 3]; Colors::COUNT] = [
    [255, 255, 255],
    [128, 128, 128],
    [84, 84, 84],
    [100, 50, 50],
    [40, 20, 20],
    [70, 70, 70],
    [19, 19, 19],
    [68, 68, 68],
    [18, 18, 18],
    [96, 48, 48],
    [36, 18, 18],
    [48, 48, 96],
    [18, 18, 36],
    [48, 96, 48],
    [18, 36, 18],
    [100, 100, 50],
    [38, 38, 19],
    [48, 48, 96],
    [18, 18, 36],
    [68, 68, 68],
    [18, 18, 18],
    [19, 19, 19],
    [55, 55, 60],
    [160, 65, 13],
    [166, 124, 82],
    [151, 109, 67],
    [100, 0, 0],
    [69, 19, 19],
    [105, 55, 60],
    [75, 75, 75],
    [150, 150, 255],
    [150, 255, 150],
    [0, 0, 0],
    [255, 100, 100],
    [68, 68, 68],
    [18, 18, 18],
];

impl Default for Colors {
    fn default() -> Self {
        Self(PLAIN)
    }
}

impl Colors {
    pub const COUNT: usize = 36;

    /// Из сохранённых настроек: неполный список — обычные цвета.
    pub fn from_list(list: &[[u8; 3]]) -> Self {
        list.try_into().map_or_else(|_| Self::default(), Self)
    }

    /// Прочитать `color.txt`: в нём важны только строки из трёх чисел.
    pub fn read(path: &Path) -> Result<Vec<[u8; 3]>, String> {
        let data = std::fs::read(path).map_err(|e| t!("не удалось прочитать файл: {}", e))?;
        let text = mmd_format::text::decode_any(&data);
        let line = |line: &str| {
            let numbers: Vec<u8> = line.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
            <[u8; 3]>::try_from(numbers).ok()
        };
        let found: Vec<[u8; 3]> = text.lines().filter_map(line).collect();
        if found.len() == Self::COUNT {
            Ok(found)
        } else {
            Err(t!("в файле цветов {} строк вместо {}", found.len(), Self::COUNT))
        }
    }

    fn at(&self, index: usize) -> Color32 {
        let [r, g, b] = self.0[index];
        Color32::from_rgb(r, g, b)
    }
    fn shade(&self, index: usize) -> Shade {
        (self.at(index), self.at(index + 1))
    }

    pub fn text(&self) -> Color32 {
        self.at(0)
    }
    pub fn background(&self) -> Shade {
        self.shade(1)
    }
    pub fn bone_frame(&self) -> Shade {
        self.shade(3)
    }
    pub fn frames(&self) -> Shade {
        self.shade(5)
    }
    pub fn curve(&self) -> Shade {
        self.shade(7)
    }
    pub fn model(&self) -> Shade {
        self.shade(9)
    }
    pub fn camera(&self) -> Shade {
        self.shade(11)
    }
    pub fn light(&self) -> Shade {
        self.shade(13)
    }
    pub fn accessory(&self) -> Shade {
        self.shade(15)
    }
    pub fn view(&self) -> Shade {
        self.shade(17)
    }
    pub fn play(&self) -> Shade {
        self.shade(19)
    }
    pub fn shadow(&self) -> Shade {
        self.shade(34)
    }
    /// Клетки шкалы: чётная и нечётная строка.
    pub fn cells(&self) -> [Color32; 2] {
        [self.at(21), self.at(22)]
    }
    pub fn cell_line(&self) -> Color32 {
        self.at(23)
    }
    pub fn names(&self) -> [Color32; 2] {
        [self.at(24), self.at(25)]
    }
    pub fn name_line(&self) -> Color32 {
        self.at(26)
    }
    pub fn chosen(&self) -> [Color32; 2] {
        [self.at(27), self.at(28)]
    }
    pub fn every(&self) -> Color32 {
        self.at(29)
    }
    pub fn fifth(&self) -> Color32 {
        self.at(30)
    }
    pub fn current(&self) -> Color32 {
        self.at(31)
    }
    pub fn name(&self) -> Color32 {
        self.at(32)
    }
    pub fn chosen_name(&self) -> Color32 {
        self.at(33)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_of_colors_is_read_by_its_numbers() {
        let path = std::env::temp_dir().join(format!("sabi-colors-{}.txt", std::process::id()));
        let mut text = "MMD\r\n文字色\r\n\r\n".to_owned();
        (0..Colors::COUNT).for_each(|i| text += &format!("{i},{i}, 7\r\nподпись\r\n"));
        std::fs::write(&path, &text).unwrap();
        let read = Colors::read(&path).unwrap();
        std::fs::write(&path, "1,2,3").unwrap();
        assert!(Colors::read(&path).is_err());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(Colors::from_list(&read).current(), Color32::from_rgb(31, 31, 7));
        assert_eq!(Colors::from_list(&[]), Colors::default());
    }
}
