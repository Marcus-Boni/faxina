//! O mapa de Explorar: que bloco fica onde, e o que a Limpeza oferece em cada pasta. Só contas; quem desenha é
//! `ui::explore`.
use crate::state::loose;
use faxina_core::Place;
use faxina_core::disk::tree::Tree;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Lado mínimo, em pontos, de um bloco que se pode clicar.
const SMALLEST: f32 = 28.0;
/// Mais que isto deixa de ser um mapa e vira mosaico.
const MOST: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tile {
    Folder(u32),
    /// Os arquivos soltos da pasta aberta.
    Loose,
    /// As pastas que não couberam.
    Rest,
}
impl Tile {
    /// Chave do bloco na tela.
    pub fn key(self) -> String {
        match self {
            Tile::Folder(id) => format!("m-{id}"),
            Tile::Loose => "m-loose".into(),
            Tile::Rest => "m-rest".into(),
        }
    }
}
#[derive(Debug)]
pub struct Block {
    pub tile: Tile,
    pub bytes: u64,
    /// Esquerda, topo, largura e altura, em frações do mapa.
    pub at: [f32; 4],
}
#[derive(Debug, Default)]
pub struct Map {
    pub blocks: Vec<Block>,
    /// Quantas subpastas têm bloco próprio: sempre as maiores.
    pub shown: usize,
    /// (quantas, bytes) das que não têm.
    pub rest: Option<(usize, u64)>,
}

/// O maior número de pastas em que todo bloco clicável ainda dá para clicar.
pub fn layout(t: &Tree, at: u32, area: [f32; 2]) -> Map {
    let size = |c: &u32| t.folders[*c as usize].physical;
    let kids = &t.folders[at as usize].children;
    let kids = &kids[..kids.partition_point(|c| size(c) > 0)];
    let (place, loose) = loose(t, at);
    if area[0].min(area[1]) < SMALLEST {
        return Map::default();
    }
    for n in (0..=kids.len().min(MOST)).rev() {
        let left = &kids[n..];
        let rest = (left.len(), left.iter().map(size).sum::<u64>());
        // Sem lugar para "Mais N pastas", elas viram uma frase embaixo do mapa.
        for tell in [true, false] {
            // Mas só se pesam menos que as desenhadas: senão o mapa mostraria a menor parte como se fosse tudo.
            if !tell && n > 0 && rest.1 >= size(&kids[n - 1]) {
                continue;
            }
            let mut tiles: Vec<(Tile, u64)> = kids[..n]
                .iter()
                .map(|c| (Tile::Folder(*c), size(c)))
                .collect();
            if loose > 0 {
                tiles.insert(place.min(n), (Tile::Loose, loose));
            }
            if tell && rest.0 > 0 {
                tiles.push((Tile::Rest, rest.1));
            }
            let sizes: Vec<u64> = tiles.iter().map(|x| x.1).collect();
            let blocks = tiles.into_iter().zip(squares(&sizes, area));
            let blocks: Vec<Block> = blocks
                .map(|((tile, bytes), at)| Block { tile, bytes, at })
                .collect();
            let fits = |b: &Block| {
                let side = (b.at[2] * area[0]).min(b.at[3] * area[1]);
                b.tile == Tile::Loose || side >= SMALLEST
            };
            if blocks.iter().all(fits) {
                return Map {
                    blocks,
                    shown: n,
                    rest: (rest.0 > 0).then_some(rest),
                };
            }
        }
    }
    Map::default()
}

/// Retângulos proporcionais aos tamanhos, o mais quadrados possível (Bruls, Huizing e van Wijk, 2000).
fn squares(sizes: &[u64], area: [f32; 2]) -> Vec<[f32; 4]> {
    let [w, h] = area.map(f64::from);
    let total: f64 = sizes.iter().map(|&b| b as f64).sum();
    let areas: Vec<f64> = sizes.iter().map(|&b| b as f64 / total * w * h).collect();
    let (mut x, mut y, mut wide, mut tall) = (0.0, 0.0, w, h);
    let (mut out, mut i) = (vec![], 0);
    while i < areas.len() {
        // Cada fileira encosta no lado menor do que sobrou.
        let side = wide.min(tall);
        let worst = |row: &[f64]| {
            let thick = row.iter().sum::<f64>() / side;
            let one = |a: &f64| (a / thick / thick).max(thick * thick / a);
            row.iter().map(one).fold(0.0, f64::max)
        };
        let mut n = 1;
        while i + n < areas.len() && worst(&areas[i..=i + n]) <= worst(&areas[i..i + n]) {
            n += 1;
        }
        let row = &areas[i..i + n];
        let thick = row.iter().sum::<f64>() / side;
        let mut along = 0.0;
        for a in row {
            let long = a / thick;
            let [l, t, rw, rh] = if wide >= tall {
                [x, y + along, thick, long]
            } else {
                [x + along, y, long, thick]
            };
            out.push([l / w, t / h, rw / w, rh / h].map(|v| v as f32));
            along += long;
        }
        if wide >= tall {
            (x, wide) = (x + thick, wide - thick);
        } else {
            (y, tall) = (y + thick, tall - thick);
        }
        i += n;
    }
    out
}

/// O que a Limpeza oferece em uma pasta.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mark {
    /// No máximo isto sai dela.
    pub bytes: u64,
    /// Sai inteira.
    pub whole: bool,
}
pub type Marks = HashMap<u32, Mark>;

/// Os alvos da Limpeza, pelo nome de cada pasta do caminho.
#[derive(Default)]
struct Node {
    kids: HashMap<String, Node>,
    own: Option<Mark>,
}
impl Node {
    /// Um alvo dentro de outro sai com ele: vale o maior, nunca a soma.
    fn bytes(&self) -> u64 {
        let inside = self.kids.values().map(Node::bytes).sum();
        self.own.map_or(0, |m| m.bytes).max(inside)
    }
}

/// Junta os lugares que os itens limpam às pastas da varredura. Lê o disco; rode fora da thread da tela.
pub fn marks(t: &Tree, places: &[Place]) -> Marks {
    let plain = |p: &Path| {
        let p = p.to_string_lossy().to_lowercase();
        p.trim_start_matches(r"\\?\")
            .trim_end_matches('\\')
            .to_owned()
    };
    let root = plain(&t.root);
    let mut top = Node::default();
    // O caminho pode passar por um atalho. Vizinhos têm a mesma pasta em volta, e uma pasta temporária tem milhares.
    let mut last: Option<(&Path, PathBuf)> = None;
    for p in places {
        let (Some(dir), Some(name)) = (p.path.parent(), p.path.file_name()) else {
            continue;
        };
        if last.as_ref().is_none_or(|(d, _)| *d != dir) {
            last = Some((dir, dir.canonicalize().unwrap_or_else(|_| dir.into())));
        }
        let real = plain(&last.as_ref().unwrap().1.join(name));
        // De outro disco.
        let Some(rest) = real.strip_prefix(&root).and_then(|r| r.strip_prefix('\\')) else {
            continue;
        };
        let at = rest.split('\\').fold(&mut top, |n, name| {
            n.kids.entry(name.to_owned()).or_default()
        });
        let was = at.own.map_or((0, false), |m| (m.bytes, m.whole));
        at.own = Some(Mark {
            bytes: p.bytes.max(was.0),
            whole: p.whole || was.1,
        });
    }
    let mut out = Marks::new();
    settle(t, 0, top, &mut out);
    out
}
fn settle(t: &Tree, id: u32, mut n: Node, out: &mut Marks) -> u64 {
    let f = &t.folders[id as usize];
    let mut inside = 0;
    for &c in &f.children {
        if n.kids.is_empty() {
            break;
        }
        if let Some(kid) = n.kids.remove(&t.folders[c as usize].name.to_lowercase()) {
            inside += settle(t, c, kid, out);
        }
    }
    // O que sobrou é arquivo, ou pasta que a varredura não viu: conta para esta.
    inside += n.kids.values().map(Node::bytes).sum::<u64>();
    let whole = n.own.is_some_and(|m| m.whole);
    let bytes = match n.own {
        Some(m) if m.whole => f.physical,
        own => own.map_or(0, |m| m.bytes).max(inside).min(f.physical),
    };
    if bytes > 0 {
        out.insert(id, Mark { bytes, whole });
    }
    bytes
}

/// Dentro de uma pasta que sai inteira, tudo sai.
pub fn mark(t: &Tree, m: &Marks, id: u32) -> Option<Mark> {
    let mut up = Some(id);
    while let Some(at) = up {
        if m.get(&at).is_some_and(|m| m.whole) {
            let bytes = t.folders[id as usize].physical;
            return Some(Mark { bytes, whole: true });
        }
        up = t.folders[at as usize].parent;
    }
    m.get(&id).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faxina_core::disk::tree::{Folder, Mode};

    /// (pai, nome, bytes), o pai sempre antes e os irmãos do maior para o menor.
    fn tree(root: impl Into<PathBuf>, of: &[(u32, &str, u64)]) -> Tree {
        let mut folders: Vec<Folder> = vec![];
        for (i, (up, name, physical)) in of.iter().enumerate() {
            if i > 0 {
                folders[*up as usize].children.push(i as u32);
            }
            folders.push(Folder {
                parent: (i > 0).then_some(*up),
                name: (*name).into(),
                physical: *physical,
                logical: *physical,
                files: 1,
                children: vec![],
            });
        }
        Tree {
            root: root.into(),
            folders,
            big: vec![],
            unread: 0,
            mode: Mode::Walk,
        }
    }
    /// Uma raiz com estas subpastas e nada solto.
    fn flat(sizes: &[u64], loose: u64) -> Tree {
        let mut of = vec![(0, "", sizes.iter().sum::<u64>() + loose)];
        of.extend(sizes.iter().map(|&b| (0, "x", b)));
        tree(r"C:\", &of)
    }

    #[test]
    fn blocks_fill_the_area_in_proportion() {
        for (n, area) in [
            (1, [596.0, 280.0]),
            (7, [300.0, 700.0]),
            (40, [1700.0, 900.0]),
        ] {
            let sizes: Vec<u64> = (1..=n).rev().map(|i| i * i * 1000).collect();
            let total: u64 = sizes.iter().sum();
            let r = squares(&sizes, area);
            assert_eq!(r.len(), sizes.len());
            for (b, [x, y, w, h]) in sizes.iter().zip(&r) {
                let part = *b as f32 / total as f32;
                assert!((w * h - part).abs() < part * 0.01);
                assert!(*x >= -1e-4 && *y >= -1e-4 && x + w < 1.0001 && y + h < 1.0001);
            }
            for (i, a) in r.iter().enumerate() {
                for b in &r[i + 1..] {
                    let wide = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
                    let tall = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
                    assert!(wide < 1e-4 || tall < 1e-4, "{a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn no_folder_block_is_too_small_to_press() {
        let many: Vec<u64> = (1..=1000).rev().map(|i| i * 1000).collect();
        // Uma pasta enorme e um monte de migalhas: nem o bloco "Mais N pastas" cabe.
        let mut crumbs = vec![1 << 40];
        crumbs.extend([1000; 200]);
        for sizes in [many, crumbs, vec![], vec![5]] {
            for (area, loose) in [
                ([596.0, 280.0], 0),
                ([1700.0, 900.0], 7000),
                ([596.0, 60.0], 1),
            ] {
                let m = layout(&flat(&sizes, loose), 0, area);
                for b in m.blocks.iter().filter(|b| b.tile != Tile::Loose) {
                    assert!(
                        b.at[2] * area[0] >= 28.0 && b.at[3] * area[1] >= 28.0,
                        "{b:?}"
                    );
                }
                // Tudo o que ocupa espaço está em um bloco ou na conta das que não couberam.
                let (left, bytes) = m.rest.unwrap_or_default();
                assert_eq!(m.shown + left, sizes.len());
                let on = |b: &&Block| b.tile != Tile::Rest;
                let sum: u64 = m.blocks.iter().filter(on).map(|b| b.bytes).sum();
                assert_eq!(sum + bytes, sizes.iter().sum::<u64>() + loose);
            }
        }
        let folders = |sizes: &[u64]| layout(&flat(sizes, 0), 0, [596.0, 280.0]);
        let mut crumbs = vec![1 << 40];
        crumbs.extend([1000; 200]);
        let m = folders(&crumbs);
        assert_eq!(
            (m.shown, m.blocks.len(), m.rest),
            (1, 1, Some((200, 200_000)))
        );
        assert_eq!(folders(&[9, 0, 0]).rest, None);
        assert_eq!(folders(&[1000; 60]).blocks.last().unwrap().tile, Tile::Rest);
        // O que ficou de fora pesa mais que uma pasta desenhada: tem de estar no mapa.
        for n in [100, 300, 1000] {
            let sizes: Vec<u64> = (0..n).map(|i| 38_000_000 / (n + i * i / 8)).collect();
            let m = folders(&sizes);
            let on = m.blocks.iter().any(|b| b.tile == Tile::Rest);
            assert!(on, "{n}: {} e {:?}", m.shown, m.rest);
        }
    }

    fn at(path: impl Into<PathBuf>, bytes: u64, whole: bool) -> Place {
        let path = path.into();
        Place { path, bytes, whole }
    }

    #[test]
    fn a_folder_never_promises_more_than_it_holds() {
        let t = tree(
            r"Q:\",
            &[
                (0, "", 100),
                (0, "Cache", 40),
                (1, "uv", 30),
                (2, "env", 8),
                (0, "ana", 20),
                (1, "outra", 5),
            ],
        );
        // "env" sai dentro de "uv"; o arquivo solto e a pasta que a varredura não viu contam para "ana".
        let places = [
            at(r"q:\CACHE\UV", 10, false),
            at(r"Q:\Cache\uv\env", 3, true),
            at(r"Q:\ana\log.txt", 4, true),
            at(r"Q:\ana\nova\x", 5, true),
            at(r"D:\Cache", 99, true),
        ];
        let m = marks(&t, &places);
        let of = |id| mark(&t, &m, id).map(|m| (m.bytes, m.whole));
        assert_eq!(of(3), Some((8, true)));
        assert_eq!(of(2), Some((10, false)));
        assert_eq!(of(1), Some((10, false)));
        assert_eq!(of(4), Some((9, false)));
        assert_eq!(of(0), Some((19, false)));
        assert_eq!(of(5), None);
        // Uma medida velha pode ser maior do que a pasta é hoje.
        let m = marks(&t, &[at(r"Q:\ana\x", 900, true)]);
        assert_eq!(mark(&t, &m, 4).unwrap().bytes, 20);
    }

    #[test]
    fn inside_a_whole_folder_everything_goes() {
        let t = tree(
            r"Q:\",
            &[(0, "", 100), (0, "a", 40), (1, "b", 30), (2, "c", 8)],
        );
        let m = marks(&t, &[at(r"Q:\a", 40, true)]);
        let of = |id| mark(&t, &m, id).map(|m| (m.bytes, m.whole));
        assert_eq!(
            [of(0), of(1), of(2), of(3)],
            [
                Some((40, false)),
                Some((40, true)),
                Some((30, true)),
                Some((8, true))
            ]
        );
    }

    /// `C:\dev` pode ser um atalho para outra pasta; a varredura só conhece a de verdade.
    #[test]
    fn marks_follow_a_shortcut_to_the_real_folder() {
        let dir = std::env::temp_dir().join(format!("faxina-app-atalho-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("real/cache")).unwrap();
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([dir.join("atalho"), dir.join("real")])
            .output()
            .unwrap();
        assert!(ok.status.success());
        let root = dir.canonicalize().unwrap();
        let t = tree(root, &[(0, "", 50), (0, "real", 40), (1, "cache", 30)]);
        let m = marks(&t, &[at(dir.join("atalho/cache"), 30, true)]);
        std::fs::remove_dir(dir.join("atalho")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(
            m.get(&2),
            Some(&Mark {
                bytes: 30,
                whole: true
            })
        );
        assert_eq!(m.get(&1).map(|m| m.whole), Some(false));
    }
}
