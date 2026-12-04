use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Score {
    pub correctness: f32,
    pub speed: f32,
    pub clarity: f32,
}

impl Score {
    pub fn total(self) -> f32 {
        self.correctness * 0.6 + self.speed * 0.2 + self.clarity * 0.2
    }
}

#[derive(Debug, Clone)]
pub struct ContestEntry {
    pub agent_id: String,
    pub score: Score,
}

#[derive(Debug, Clone, Default)]
pub struct Contest {
    pub entries: Vec<ContestEntry>,
}

impl Contest {
    pub fn submit(&mut self, entry: ContestEntry) {
        self.entries.push(entry);
    }

    pub fn leaderboard(&self) -> Vec<(&str, f32)> {
        let mut merged: BTreeMap<&str, (u32, f32)> = BTreeMap::new();
        for entry in &self.entries {
            let item = merged.entry(entry.agent_id.as_str()).or_default();
            item.0 += 1;
            item.1 += entry.score.total();
        }
        let mut output = merged
            .into_iter()
            .map(|(id, (count, total))| (id, total / count as f32))
            .collect::<Vec<_>>();
        output.sort_by(|left, right| right.1.total_cmp(&left.1));
        output
    }
}
