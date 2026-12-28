use faxina_core::{Group, Risk, Text};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lang {
    Pt,
    En,
}

impl Lang {
    pub fn from_system(tags: &[String]) -> Self {
        if tags
            .first()
            .is_some_and(|t| t.to_ascii_lowercase().starts_with("pt"))
        {
            Self::Pt
        } else {
            Self::En
        }
    }
    pub fn t<'a>(self, pt: &'a str, en: &'a str) -> &'a str {
        if self == Self::Pt { pt } else { en }
    }
    pub fn text(self, t: &Text) -> &str {
        if self == Self::Pt { &t.pt } else { &t.en }
    }

    /// Base 1024 com o rótulo "GB", igual ao Explorer do Windows.
    pub fn size(self, bytes: u64) -> String {
        let (mut v, mut u) = (bytes as f64, 0);
        while v >= 1023.95 && u < 4 {
            v /= 1024.0;
            u += 1;
        }
        let unit = ["B", "KB", "MB", "GB", "TB"][u];
        let s = if u >= 3 || (u == 2 && v < 10.0) {
            format!("{v:.1} {unit}")
        } else {
            format!("{v:.0} {unit}")
        };
        if self == Self::Pt {
            s.replace('.', ",")
        } else {
            s
        }
    }
    pub fn count(self, n: u64) -> String {
        let d = n.to_string();
        let mut out = String::new();
        for (i, c) in d.chars().enumerate() {
            if i > 0 && (d.len() - i).is_multiple_of(3) {
                out.push(if self == Self::Pt { '.' } else { ',' });
            }
            out.push(c);
        }
        out
    }
    pub fn items(self, n: usize) -> String {
        match (self, n) {
            (Self::Pt, 1) => "1 item".into(),
            (Self::Pt, _) => format!("{n} itens"),
            (_, 1) => "1 item".into(),
            _ => format!("{n} items"),
        }
    }
    fn short(self, month: &str) -> Option<&'static str> {
        const PT: [&str; 12] = [
            "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
        ];
        const EN: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let i = month.parse::<usize>().ok()?.checked_sub(1)?;
        if self == Self::Pt { PT } else { EN }.get(i).copied()
    }
    /// "2026-12-05" vira "5 dez", com o ano só quando não é o de hoje.
    pub fn day(self, day: &str, today: &str) -> String {
        let mut p = day.splitn(3, '-');
        let (Some(y), Some(m), Some(d)) = (p.next(), p.next(), p.next()) else {
            return day.into();
        };
        let Some(m) = self.short(m) else {
            return day.into();
        };
        let d = d.trim_start_matches('0');
        match (self, today.starts_with(y)) {
            (Self::Pt, true) => format!("{d} {m}"),
            (Self::Pt, false) => format!("{d} {m} {y}"),
            (_, true) => format!("{m} {d}"),
            (_, false) => format!("{m} {d}, {y}"),
        }
    }
    /// Uma conta por alto não merece dias exatos.
    pub fn about(self, days: u64) -> String {
        let (n, unit) = match days {
            0 => return self.t("menos de um dia", "less than a day").into(),
            1 => (1, self.t("dia", "day")),
            2..14 => (days, self.t("dias", "days")),
            14..60 => (days / 7, self.t("semanas", "weeks")),
            _ => (days / 30, self.t("meses", "months")),
        };
        format!("{} {n} {unit}", self.t("cerca de", "about"))
    }
    /// "2026-12" vira "dez 2026".
    pub fn month(self, month: &str) -> String {
        let named = month
            .split_once('-')
            .and_then(|(y, m)| Some(format!("{} {y}", self.short(m)?)));
        named.unwrap_or_else(|| month.into())
    }
    pub fn group(self, g: Group) -> &'static str {
        match g {
            Group::System => self.t("Windows", "Windows"),
            Group::Packages => self.t("Gerenciadores de pacotes", "Package managers"),
            Group::Projects => self.t("Projetos parados", "Idle projects"),
            Group::Editors => self.t("Editores de código", "Code editors"),
            Group::Browsers => self.t("Navegadores e apps", "Browsers and apps"),
            Group::Containers => self.t("Docker", "Docker"),
            Group::Ai => self.t("Inteligência artificial", "AI tools"),
            Group::Mobile => self.t("Android", "Android"),
            Group::Unused => self.t("Vale a pena olhar", "Worth a look"),
        }
    }
    pub fn risk(self, r: Risk) -> &'static str {
        match r {
            Risk::Safe => self.t("Seguro", "Safe"),
            Risk::Rebuild => self.t("Dá trabalho refazer", "Takes work to redo"),
            Risk::Loss => self.t("Perde dados", "Loses data"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_and_counts() {
        assert_eq!(Lang::Pt.size(0), "0 B");
        assert_eq!(Lang::Pt.size(29_420_000_000), "27,4 GB");
        assert_eq!(Lang::En.size(1023 * 1024 * 1024 + 1024 * 1000), "1.0 GB"); // arredonda para a unidade de cima
        assert_eq!(Lang::En.size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(Lang::Pt.count(8_123_456), "8.123.456");
        assert_eq!(Lang::En.count(999), "999");
    }
    #[test]
    fn dates() {
        assert_eq!(Lang::Pt.day("2026-12-05", "2026-12-26"), "5 dez");
        assert_eq!(Lang::En.day("2026-12-05", "2026-12-26"), "Dec 5");
        assert_eq!(Lang::Pt.day("2026-12-30", "2027-01-02"), "30 dez 2026");
        assert_eq!(Lang::En.day("2026-12-30", "2027-01-02"), "Dec 30, 2026");
        assert_eq!(Lang::Pt.month("2026-01"), "jan 2026");
        assert_eq!(Lang::En.month("2026-12"), "Dec 2026");
        // Um arquivo mexido à mão não derruba a tela.
        assert_eq!(Lang::Pt.day("2026-13-05", "2026-12-26"), "2026-13-05");
        assert_eq!(Lang::Pt.month("0"), "0");
    }
    #[test]
    fn system_language() {
        assert_eq!(
            Lang::from_system(&["pt-BR".into(), "en-US".into()]),
            Lang::Pt
        );
        assert_eq!(Lang::from_system(&["de-DE".into()]), Lang::En);
        assert_eq!(Lang::from_system(&[]), Lang::En);
    }
}
