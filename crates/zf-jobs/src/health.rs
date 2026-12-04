use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use zf_core::Result;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    Healthy,
    Degraded,
    Unhealthy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthReport {
    pub name: String,
    pub status: HealthStatus,
    pub detail: Option<String>,
}

#[async_trait]
pub trait HealthCheck: Send + Sync {
    fn name(&self) -> &str;
    async fn check(&self) -> Result<Option<String>>;
}

#[derive(Default)]
pub struct HealthMonitor {
    checks: Vec<Arc<dyn HealthCheck>>,
}

impl HealthMonitor {
    pub fn add(&mut self, check: Arc<dyn HealthCheck>) {
        self.checks.push(check);
    }

    pub async fn run(&self) -> Vec<HealthReport> {
        let mut reports = Vec::new();
        for check in &self.checks {
            match check.check().await {
                Ok(detail) => reports.push(HealthReport {
                    name: check.name().to_string(),
                    status: HealthStatus::Healthy,
                    detail,
                }),
                Err(error) => reports.push(HealthReport {
                    name: check.name().to_string(),
                    status: HealthStatus::Unhealthy,
                    detail: Some(error.to_string()),
                }),
            }
        }
        reports
    }
}
