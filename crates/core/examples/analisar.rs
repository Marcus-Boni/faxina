//! Mostra o que o Faxina acharia nesta máquina. Só lê: não há limpeza neste programa.
//! `analisar [dias] [pasta...]`; sem pastas, usa as detectadas.
use faxina_core::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

fn gb(b: u64) -> String {
    format!("{:.2} GB", b as f64 / 1e9)
}

fn main() {
    disk::nt::expose_cloud_placeholders();
    let mut args = std::env::args().skip(1);
    let stale_days = args.next().and_then(|d| d.parse().ok()).unwrap_or(30);
    let start = Instant::now();
    let mut project_roots: Vec<_> = args.map(Into::into).collect();
    if project_roots.is_empty() {
        project_roots = default_project_roots();
    }
    println!("pastas ({:.1?}): {project_roots:#?}", start.elapsed());
    for v in volumes() {
        println!(
            "{}: {} livres de {} ({})",
            v.letter,
            gb(v.free),
            gb(v.total),
            v.label
        );
    }

    let (cfg, cancel) = (
        Config {
            project_roots,
            stale_days,
            limits: vec![],
            protected: vec![],
            rules: vec![],
        },
        Cancel::default(),
    );
    let start = Instant::now();
    let items = Mutex::new(BTreeMap::new());
    analyze(&cfg, &cancel, &|e| {
        if let AnalyzeEvent::Item(i) = e {
            let mut all = items.lock().unwrap();
            let first = all
                .get(&i.id)
                .map_or(start.elapsed(), |&(first, _, _)| first);
            all.insert(i.id.clone(), (first, start.elapsed(), *i));
        }
    });
    println!("\nanálise: {:.1?}", start.elapsed());
    let mut items: Vec<_> = items.into_inner().unwrap().into_values().collect();
    items.sort_by_key(|(_, _, i)| (i.group, std::cmp::Reverse(i.size.bytes())));
    for (first, last, i) in &items {
        let mark = if i.preselect { 'x' } else { ' ' };
        let size = match i.size {
            Size::Exact(b) => gb(b),
            Size::UpTo(b) => format!("até {}", gb(b)),
            other => format!("{other:?}"),
        };
        print!(
            "[{mark}] {:?} {size:>12} (lógico {}) {:?} {}",
            i.group,
            gb(i.logical),
            i.risk,
            i.id
        );
        print!("  {:.1}s→{:.1}s", first.as_secs_f32(), last.as_secs_f32());
        print!(
            "{}",
            i.idle_days.map_or(String::new(), |d| format!("  {d} dias"))
        );
        print!(
            "{}",
            if i.close_first.is_empty() {
                String::new()
            } else {
                format!("  fechar {:?}", i.close_first)
            }
        );
        println!(
            "{}",
            i.blocked
                .as_ref()
                .map_or(String::new(), |b| format!("  BLOQUEADO: {}", b.pt))
        );
    }

    let start = Instant::now();
    let chosen: Vec<Item> = items.into_iter().map(|(_, _, i)| i).collect();
    let plan = simulate(&cfg, &chosen, &cancel);
    println!(
        "\nsimulação de tudo: {:.1?}, estimativa {}",
        start.elapsed(),
        gb(plan.estimate)
    );
    for s in &plan.steps {
        println!(
            "{} | {} linhas | {}",
            s.item.id,
            s.lines.len(),
            s.warning.as_ref().map_or("", |w| &w.pt)
        );
        for l in s.lines.iter().take(2) {
            println!("    {} {}", l.bytes.map_or("?".into(), gb), l.what);
        }
    }
}
