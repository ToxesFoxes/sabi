//! Сверка анкеров с PMX Editor.
//!
//! `make модель.pmx форма вид направление скелет.psk веса.pmx` — анкеры вдоль костей и веса по ним;
//! `diff а.pmx б.pmx` — чем отличаются веса двух моделей.

use mmd_format::pmx::{Pmx, WriteOptions};
use pmx_doc::anchors::{Guide, Mode, Shape, along_bone, file, from_weights, weigh};
use pmx_doc::weights::influences;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["make", model, shape, mode, guide, psk, out] => {
            let mut pmx = Pmx::from_bytes(&std::fs::read(model)?)?;
            let mut list = Vec::new();
            if shape == "веса" {
                list = from_weights(&pmx);
            } else {
                for bone in 0..pmx.bones.len() {
                    // «0+» — кубы, сдвинутые вбок: ось кости не попадает на диагональ грани.
                    let kind = Shape::ALL[shape.trim_end_matches('+').parse::<usize>()?];
                    let Some(mut anchor) = along_bone(&pmx, &list, bone, kind, false) else { continue };
                    if shape.ends_with('+') {
                        let [a, b] = [anchor.points[0], anchor.points[1]];
                        let step = [0, 1, 2].map(|n| (b[n] - a[n]) * 0.07);
                        anchor.points.iter_mut().for_each(|p| (0..3).for_each(|n| p[n] += step[n]));
                    }
                    list.push(anchor);
                }
            }
            for anchor in &mut list {
                (anchor.mode, anchor.guide) = (Mode::ALL[mode.parse::<usize>()?], Guide::ALL[guide.parse::<usize>()?]);
            }
            std::fs::write(psk, file::write(&pmx, &list, false))?;
            let changed = weigh::apply(&mut pmx, &list, &(0..list.len()).collect::<Vec<_>>(), false);
            println!("анкеров {}, вершин {changed} из {}", list.len(), pmx.vertices.len());
            std::fs::write(out, pmx.to_bytes_with(&WriteOptions::default())?)?;
        }
        // Простая копия, которую PMX Editor откроет: без повторов текстур и в PMX 2.1.
        ["plain", model, out] => {
            let mut pmx = Pmx::from_bytes(&std::fs::read(model)?)?;
            pmx.textures.iter_mut().enumerate().for_each(|(n, t)| *t = format!("{n}.png"));
            pmx.header.version = 2.1;
            std::fs::write(out, pmx.to_bytes_with(&WriteOptions::default())?)?;
        }
        ["diff", a, b] => {
            let (a, b) = (Pmx::from_bytes(&std::fs::read(a)?)?, Pmx::from_bytes(&std::fs::read(b)?)?);
            assert_eq!(a.vertices.len(), b.vertices.len(), "это разные модели");
            let (mut other, mut kind, mut worst) = (0, 0, 0.0f32);
            for (n, (x, y)) in a.vertices.iter().zip(&b.vertices).enumerate() {
                let (p, q) = (influences(&x.skinning), influences(&y.skinning));
                let share = |list: &[(i32, f32)], bone: i32| list.iter().find(|(b, _)| *b == bone).map_or(0.0, |p| p.1);
                let far = p.iter().chain(&q).map(|(b, _)| (share(&p, *b) - share(&q, *b)).abs()).fold(0.0, f32::max);
                worst = worst.max(far);
                kind += usize::from(std::mem::discriminant(&x.skinning) != std::mem::discriminant(&y.skinning));
                if far > 1e-3 {
                    if other < 8 {
                        println!("{n}: {:?}\n     {:?}", x.skinning, y.skinning);
                    }
                    other += 1;
                }
            }
            println!("вершин {}, иной вес {other}, иной вид {kind}, наибольшая разница {worst}", a.vertices.len());
        }
        _ => println!("make модель форма вид направление скелет веса | diff а б"),
    }
    Ok(())
}
