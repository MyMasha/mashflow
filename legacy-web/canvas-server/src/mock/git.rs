//! Port of `src/mocks/git-repository-handlers.ts`.

use axum::body::Body;
use axum::http::{Method, Response};
use rand::Rng;
use serde_json::{json, Value};

use super::{delay_ms, iso_offset_ms, json, match_path, now_ms, ok, MockRequest, MockState};

pub struct GitState {
    github: Vec<Value>,
    gitlab: Vec<Value>,
    bitbucket: Vec<Value>,
    branches: Vec<Value>,
}

fn generate_repositories(count: usize, provider: &str) -> Vec<Value> {
    let mut rng = rand::thread_rng();
    (0..count)
        .map(|i| {
            json!({
                "id": format!("{}", i + 1),
                "full_name": format!("user/repo-{}", i + 1),
                "git_provider": provider,
                "is_public": rng.gen::<f64>() > 0.3,
                "stargazers_count": (rng.gen::<f64>() * 1000.0).floor() as i64,
                "pushed_at": iso_offset_ms(now_ms(), -((rng.gen::<f64>() * 90.0 * 86_400_000.0) as i64)),
            })
        })
        .collect()
}

fn generate_branches(count: usize) -> Vec<Value> {
    let mut rng = rand::thread_rng();
    (0..count)
        .map(|i| {
            let name = match i {
                0 => "main".to_string(),
                1 => "develop".to_string(),
                _ => format!("feature/branch-{i}"),
            };
            json!({
                "name": name,
                "commit_sha": format!("abc123{i:03}"),
                "protected": i == 0,
                "last_push_date": iso_offset_ms(now_ms(), -((rng.gen::<f64>() * 7.0 * 86_400_000.0) as i64)),
            })
        })
        .collect()
}

impl GitState {
    pub fn new() -> Self {
        Self {
            github: generate_repositories(120, "github"),
            gitlab: generate_repositories(120, "gitlab"),
            bitbucket: generate_repositories(120, "bitbucket"),
            branches: generate_branches(25),
        }
    }

    fn repos(&self, provider: &str) -> Vec<Value> {
        match provider {
            "github" => self.github.clone(),
            "gitlab" => self.gitlab.clone(),
            "bitbucket" => self.bitbucket.clone(),
            _ => Vec::new(),
        }
    }
}

fn int_param(req: &MockRequest<'_>, key: &str, default: i64) -> i64 {
    req.param(key)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

pub async fn handle(state: &MockState, req: &MockRequest<'_>) -> Option<Response<Body>> {
    if req.method != Method::GET {
        return None;
    }
    let p = req.path;
    let git = &state.git;

    if match_path("/api/user/repositories", p).is_some() {
        delay_ms(500).await;
        let Some(provider) = req.param("selected_provider").filter(|s| !s.is_empty()) else {
            return Some(json(401, json!("Git provider token required. (such as GitHub).")));
        };
        let page = int_param(req, "page", 1);
        let per_page = int_param(req, "per_page", 30);
        let sort = req.param("sort").unwrap_or("pushed");
        let mut repos = git.repos(provider);
        if sort == "pushed" {
            repos.sort_by(|a, b| b["pushed_at"].as_str().cmp(&a["pushed_at"].as_str()));
        } else if sort == "stars" {
            repos.sort_by(|a, b| b["stargazers_count"].as_i64().cmp(&a["stargazers_count"].as_i64()));
        }
        if let Some(installation) = req.param("installation_id") {
            if provider == "github" {
                let idx = installation.parse::<usize>().unwrap_or(0);
                let start = (idx * 20).min(repos.len());
                let end = (start + 20).min(repos.len());
                repos = repos[start..end].to_vec();
            }
        }
        let start = (((page - 1) * per_page).max(0) as usize).min(repos.len());
        let end = ((start as i64 + per_page) as usize).min(repos.len());
        let mut page_items = repos[start..end].to_vec();
        let has_next = ((page - 1) * per_page + per_page) < repos.len() as i64;
        let has_prev = page > 1;
        let total_pages = (repos.len() as f64 / per_page as f64).ceil() as i64;
        if (has_next || has_prev) && !page_items.is_empty() {
            let mut links = Vec::new();
            if has_prev {
                links.push(format!("</api/user/repositories?page={}&per_page={per_page}>; rel=\"prev\"", page - 1));
            }
            if has_next {
                links.push(format!("</api/user/repositories?page={}&per_page={per_page}>; rel=\"next\"", page + 1));
            }
            links.push(format!("</api/user/repositories?page={total_pages}&per_page={per_page}>; rel=\"last\""));
            links.push(format!("</api/user/repositories?page=1&per_page={per_page}>; rel=\"first\""));
            page_items[0]["link_header"] = json!(links.join(", "));
        }
        return Some(ok(json!(page_items)));
    }

    if match_path("/api/user/search/repositories", p).is_some() {
        delay_ms(300).await;
        let Some(provider) = req.param("selected_provider").filter(|s| !s.is_empty()) else {
            return Some(json(401, json!("Git provider token required.")));
        };
        let query = req.param("query").unwrap_or("").to_lowercase();
        let per_page = int_param(req, "per_page", 5).max(0) as usize;
        let sort = req.param("sort").unwrap_or("stars");
        let desc = req.param("order").unwrap_or("desc") == "desc";
        let mut repos: Vec<Value> = git
            .repos(provider)
            .into_iter()
            .filter(|r| r["full_name"].as_str().unwrap_or("").to_lowercase().contains(&query))
            .collect();
        if sort == "stars" {
            repos.sort_by(|a, b| {
                let (a, b) = (a["stargazers_count"].as_i64(), b["stargazers_count"].as_i64());
                if desc { b.cmp(&a) } else { a.cmp(&b) }
            });
        }
        repos.truncate(per_page);
        return Some(ok(json!(repos)));
    }

    if match_path("/api/user/repository/branches", p).is_some() {
        delay_ms(300).await;
        if req.param("repository").is_none() {
            return Some(json(400, json!("Repository parameter is required")));
        }
        let page = int_param(req, "page", 1);
        let per_page = int_param(req, "per_page", 30);
        let total = git.branches.len();
        let start = (((page - 1) * per_page).max(0) as usize).min(total);
        let end = ((start as i64 + per_page) as usize).min(total);
        return Some(ok(json!({
            "branches": git.branches[start..end],
            "has_next_page": end < total,
            "current_page": page,
            "per_page": per_page,
            "total_count": total,
        })));
    }

    if match_path("/api/user/search/branches", p).is_some() {
        delay_ms(200).await;
        if req.param("repository").is_none() {
            return Some(json(400, json!("Repository parameter is required")));
        }
        let query = req.param("query").unwrap_or("").to_lowercase();
        let per_page = int_param(req, "per_page", 30).max(0) as usize;
        let branches: Vec<Value> = git
            .branches
            .iter()
            .filter(|b| b["name"].as_str().unwrap_or("").to_lowercase().contains(&query))
            .take(per_page)
            .cloned()
            .collect();
        return Some(ok(json!(branches)));
    }

    if match_path("/api/git/changes", p).is_some() {
        return Some(ok(json!([
            { "path": "src/components/hello.tsx", "status": "UPDATED" },
            { "path": "src/utils/new-helper.ts", "status": "ADDED" },
            { "path": "src/old-module.py", "status": "DELETED" },
        ])));
    }
    if match_path("/api/git/diff", p).is_some() {
        return Some(ok(json!({
            "original": "def greet(name):\n    return f\"Hello, {name}!\"\n",
            "modified": "def greet(name: str) -> str:\n    return f\"Hello, {name}! Welcome.\"\n",
        })));
    }
    None
}
