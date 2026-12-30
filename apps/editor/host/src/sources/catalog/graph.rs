use super::*;

impl Catalog {
    pub(super) fn resolve(&mut self) {
        self.lookups = Default::default();
        let schema = crate::library::material::schema();
        let mut refs = HashMap::new();
        let mut names: HashMap<String, Vec<usize>> = HashMap::new();
        let mut packages: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, p) in self.packages.iter().enumerate() {
            let stem = Path::new(&p.file)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .to_lowercase();
            packages.entry(stem).or_default().push(i);
        }
        for (i, r) in self.rows.iter().enumerate() {
            refs.insert((r.package, r.reference), i);
            if r.reference > 0 {
                names.entry(r.path.to_lowercase()).or_default().push(i)
            }
        }
        for i in 0..self.rows.len() {
            let mut links = std::mem::take(&mut self.rows[i].links);
            let row = &self.rows[i];
            if row.reference < 0 {
                links.push(Link {
                    field: "Import".into(),
                    reference: Some(row.reference),
                    expected: row.class.clone(),
                    path: row.path.clone(),
                    ..Default::default()
                });
            }
            for l in &mut links {
                let status = match l.reference {
                    None => "absent",
                    Some(0) => "null",
                    Some(n) if n > 0 => match refs.get(&(row.package, n)) {
                        Some(&target)
                            if l.path.is_empty()
                                || self.rows[target].path.eq_ignore_ascii_case(&l.path) =>
                        {
                            l.targets.push(target);
                            "local"
                        }
                        _ => {
                            if self.packages[row.package].direct {
                                "invalid"
                            } else {
                                "unverified"
                            }
                        }
                    },
                    Some(n) => {
                        if let Some(&imp) = refs.get(&(row.package, n)) {
                            l.expected = self.rows[imp].class.clone();
                            l.path = self.rows[imp].path.clone()
                        }
                        let key = l.path.to_lowercase();
                        let stem = key.split('.').next().unwrap_or("");
                        let Some(pkgs) = packages.get(stem) else {
                            l.status = if key.is_empty() {
                                "invalid"
                            } else {
                                "missing-package"
                            }
                            .into();
                            continue;
                        };
                        l.targets = names.get(&key).cloned().unwrap_or_default();
                        // A USX and a UTX can share a stem. Only a unique typed
                        // export in fully inspected packages disambiguates them.
                        if pkgs.len() > 1
                            && !l.expected.is_empty()
                            && key.contains('.')
                            && pkgs.iter().all(|&p| self.packages[p].direct)
                            && pkgs
                                .iter()
                                .filter_map(|&p| {
                                    Path::new(&self.packages[p].file)
                                        .extension()?
                                        .to_str()
                                        .map(str::to_ascii_lowercase)
                                })
                                .collect::<std::collections::HashSet<_>>()
                                .len()
                                == pkgs.len()
                        {
                            l.targets.retain(|&j| {
                                pkgs.contains(&self.rows[j].package)
                                    && self.rows[j].class.eq_ignore_ascii_case(&l.expected)
                            });
                            if l.targets.len() == 1 {
                                "external"
                            } else {
                                "ambiguous-package"
                            }
                        } else if pkgs.len() > 1 {
                            "ambiguous-package"
                        } else if l.expected == "Core.Package" && key == stem {
                            "package"
                        } else if l.targets.len() > 1 {
                            "ambiguous-object"
                        } else if let Some(&to) = l.targets.first() {
                            if l.expected.is_empty()
                                && !self.packages[row.package].direct
                                && schema[&row.class][&l.field] == ""
                                && schema[&self.rows[to].class].is_object()
                                && self.rows[to].package == pkgs[0]
                                && key.contains('.')
                            {
                                // Snapshot links lack the import table. Only accept a unique
                                // qualified path and a compatible material slot and target.
                                "external"
                            } else if l.expected.is_empty() {
                                "unverified"
                            } else if !l.expected.eq_ignore_ascii_case(&self.rows[to].class) {
                                "class-mismatch"
                            } else {
                                "external"
                            }
                        } else if !self.packages[pkgs[0]].direct {
                            "unverified"
                        } else {
                            "missing-object"
                        }
                    }
                };
                l.status = status.into();
            }
            for (j, l) in links.iter().enumerate() {
                if matches!(l.status.as_str(), "local" | "external") {
                    self.rows[l.targets[0]].users.push((i, j))
                }
            }
            self.rows[i].links = links;
        }
    }
    fn summary(&self, i: usize) -> Value {
        let r = &self.rows[i];
        json!({"id":i,"row":{"package":r.package,"reference":r.reference,"path":r.path,"kind":r.kind,"class":r.class,"issue":r.issue},"file":self.packages[r.package].file,"links":r.links.len(),"users":r.users.len()})
    }
    pub fn page(&self, q: &Value) -> Value {
        let search = string(q, "search").to_lowercase();
        let folder = string(q, "folder");
        let file = string(q, "file");
        let view = string(q, "view");
        let ty = string(q, "kind");
        let skip = q["skip"].as_u64().unwrap_or(0) as usize;
        let mut total = 0;
        let mut counts = BTreeMap::new();
        let mut results = vec![];
        for (i, r) in self.rows.iter().enumerate() {
            let path = &self.packages[r.package].file;
            if (!file.is_empty() && file != path)
                || (!folder.is_empty() && folder != path.rsplit_once('/').map_or(".", |x| x.0))
            {
                continue;
            }
            if !match view {
                "imports" => r.reference < 0,
                "errors" => {
                    !r.issue.is_empty()
                        || r.links.iter().any(|l| {
                            !matches!(
                                l.status.as_str(),
                                "local" | "external" | "package" | "absent" | "null"
                            )
                        })
                }
                "exports" => r.reference > 0,
                _ => {
                    r.reference > 0
                        && (r.kind != "other" && r.kind != "unsupported"
                            || matches!(
                                r.class.as_str(),
                                "Engine.Cubemap" | "Fire.FireTexture" | "Fire.WetTexture"
                            ))
                }
            } {
                continue;
            }
            if !search.is_empty()
                && !r.path.to_lowercase().contains(&search)
                && !r.class.to_lowercase().contains(&search)
                && (file.is_empty() || search != r.reference.to_string())
            {
                continue;
            }
            let kind = if matches!(
                r.class.as_str(),
                "Engine.Cubemap" | "Fire.FireTexture" | "Fire.WetTexture"
            ) {
                "material"
            } else {
                r.kind.as_str()
            };
            *counts.entry(kind).or_insert(0usize) += 1;
            if !ty.is_empty() && ty != kind {
                continue;
            }
            if total >= skip && results.len() < 80 {
                results.push(self.summary(i))
            }
            total += 1;
        }
        json!({"total":total,"rows":results,"counts":counts})
    }
    pub fn details(&self, i: usize) -> io::Result<Value> {
        let r = self.rows.get(i).ok_or_else(|| err("Unknown object"))?;
        let mut v = self.summary(i);
        v["surface"] = json!(r.surface);
        Ok(v)
    }
}

impl Catalog {
    /// Revision-local row IDs disambiguate equal export numbers in different packages.
    pub fn plan(&self, roots: &[Value]) -> io::Result<Value> {
        use std::collections::BTreeSet;
        if roots.is_empty() || roots.len() > 256 {
            return Err(err("Selection limit"));
        }
        let mut pending = Vec::new();
        for root in roots {
            let i = root
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| err("Unknown object"))?;
            if self.rows.get(i).is_none_or(|r| r.reference <= 0) {
                return Err(err("Expected an export"));
            }
            pending.push(i);
        }
        let mut seen = BTreeSet::new();
        let mut unresolved = 0;
        let mut metadata = 0;
        let mut types = BTreeMap::new();
        while let Some(i) = pending.pop() {
            if !seen.insert(i) {
                continue;
            }
            if seen.len() > 10000 {
                return Err(err("Plan limit"));
            }
            let row = &self.rows[i];
            if !self.packages[row.package].direct {
                metadata += 1
            }
            *types.entry(&row.kind).or_insert(0usize) += 1;
            if !row.issue.is_empty() {
                unresolved += 1
            }
            for link in &row.links {
                if matches!(link.field.as_str(), "Class" | "Base" | "Outer") {
                    continue;
                }
                match link.status.as_str() {
                    "local" | "external" => pending.push(link.targets[0]),
                    "null" | "absent" | "package" => {}
                    _ => unresolved += 1,
                }
            }
        }
        Ok(
            json!({"revision":self.revision,"types":types,"unresolved":unresolved,"metadata":metadata,"ids":seen}),
        )
    }
}
