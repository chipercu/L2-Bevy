use super::{csg::Operation, polygon::Polygon, transform::Affine};
/// Raw operation is retained independently from the verified interpretation.
pub struct Brush {
    pub source_ref: i32,
    pub order_index: usize,
    pub raw_operation: Option<i32>,
    pub polygons: Vec<Polygon>,
}
impl Brush {
    /// Caller supplies verified transform; never infer identity for missing data.
    pub fn transformed(
        &self,
        transform: &Affine,
        epsilon: f64,
    ) -> Result<Vec<Polygon>, &'static str> {
        if self.source_ref <= 0 || self.polygons.is_empty() {
            return Err("invalid brush");
        }
        self.polygons
            .iter()
            .map(|p| {
                if p.surface.brush_ref != self.source_ref {
                    return Err("brush provenance mismatch");
                }
                let q = transform.polygon(p).ok_or("invalid brush transform")?;
                if let Some(reason) = q.boundary_error(epsilon, false) {
                    eprintln!(
                        "brush {} order {} polygon {} transformed: {}",
                        self.source_ref, self.order_index, p.surface.polygon_index, reason
                    );
                    return Err("invalid transformed polygon");
                }
                Ok(q)
            })
            .collect()
    }
}
/// Explicit resolved operation; raw legacy enum mapping remains external.
pub struct ResolvedBrush<'a> {
    pub brush: &'a Brush,
    pub operation: Operation,
    pub transform: &'a Affine,
}

/// Evaluate an explicitly resolved brush sequence. No legacy enum inference.
/// Shared partition/clipping budget plus input vertex accounting.
pub fn rebuild(
    brushes: &[ResolvedBrush<'_>],
    epsilon: f64,
    stage_budget: usize,
) -> Result<Vec<Polygon>, &'static str> {
    rebuild_observed(brushes, epsilon, stage_budget, |_, _, _| Ok(()))
}
/// Observe only completed operations; callback errors stop compilation.
/// Groups are borrowed, not copied. No checkpoint is trusted as input yet.
pub fn rebuild_observed(
    brushes: &[ResolvedBrush<'_>],
    epsilon: f64,
    stage_budget: usize,
    observe: impl FnMut(usize, usize, &[Vec<Polygon>]) -> Result<(), &'static str>,
) -> Result<Vec<Polygon>, &'static str> {
    rebuild_resume(brushes, epsilon, stage_budget, None, observe)
}
/// Resume only from a checkpoint whose identity was verified by the offline caller.
pub fn rebuild_resume(
    brushes: &[ResolvedBrush<'_>],
    epsilon: f64,
    mut stage_budget: usize,
    resume: Option<super::checkpoint::Checkpoint>,
    mut observe: impl FnMut(usize, usize, &[Vec<Polygon>]) -> Result<(), &'static str>,
) -> Result<Vec<Polygon>, &'static str> {
    if !epsilon.is_finite() || epsilon <= 0. || stage_budget == 0 {
        return Err("invalid rebuild limits");
    }
    let mut replay_budget = stage_budget;
    let mut history = Vec::new();
    let (start, mut groups) = if let Some(c) = resume {
        let step = c.step as usize;
        if epsilon != 1e-8 || step > brushes.len() || c.remaining as usize > stage_budget {
            return Err("invalid resume limits");
        }
        let refs: std::collections::BTreeSet<_> =
            brushes[..step].iter().map(|b| b.brush.source_ref).collect();
        if c.groups.iter().any(|g| {
            g.is_empty()
                || g.iter()
                    .any(|p| !refs.contains(&p.surface.brush_ref) || !p.validate_convex(epsilon))
        }) {
            return Err("invalid resume geometry");
        }
        stage_budget = c.remaining as usize;
        (step, c.groups)
    } else {
        (0, Vec::new())
    };
    let mut previous = None;
    let mut refs = std::collections::BTreeSet::new();

    for (step, b) in brushes.iter().enumerate() {
        if previous.is_some_and(|i| i >= b.brush.order_index) || !refs.insert(b.brush.source_ref) {
            return Err("invalid brush order or duplicate reference");
        }
        previous = Some(b.brush.order_index);
        if step < start {
            let p = b.brush.transformed(b.transform, epsilon)?;
            if !super::csg::validate_closed_edges(&p, epsilon) {
                return Err("open brush boundary");
            }
            history.push(Operand::new(&p, b.operation, epsilon, &mut replay_budget)?);
            continue;
        }
        for p in &b.brush.polygons {
            stage_budget = stage_budget
                .checked_sub(p.vertices.len())
                .ok_or("rebuild budget exceeded")?;
        }
        let p = b.brush.transformed(b.transform, epsilon)?;
        if !super::csg::validate_closed_edges(&p, epsilon) {
            return Err("open brush boundary");
        }
        let before = groups.iter().map(Vec::len).sum::<usize>();
        let mut solid = Vec::new();
        let mut untouched = Vec::new();
        for group in groups.drain(..) {
            if super::csg::separated_bounds(&group, &p, epsilon) {
                if b.operation != Operation::Intersect {
                    untouched.push(group);
                }
            } else {
                solid.extend(group);
            }
        }
        let local_input = solid.len();
        let operand = Operand::new(&p, b.operation, epsilon, &mut stage_budget)?;
        solid = match apply_operand(solid, p, &operand, &history, epsilon, &mut stage_budget) {
            Ok(q) => q,
            Err(e) => {
                eprintln!(
                    "CSG failed at brush {} order {} operation {:?}, accumulator {} polygons, remaining budget {}: {}",
                    b.brush.source_ref, b.brush.order_index, b.operation, before, stage_budget, e
                );
                return Err(e);
            }
        };
        history.push(operand);
        let local_output = solid.len();
        if !solid.is_empty() {
            untouched.push(solid);
        }
        groups = untouched;
        observe(step + 1, stage_budget, &groups)?;
        eprintln!(
            "CSG brush {} order {} {:?}: {} -> {} polygons, groups {}, budget {}, local polygons {local_input} -> {local_output}",
            b.brush.source_ref,
            b.brush.order_index,
            b.operation,
            before,
            groups.iter().map(Vec::len).sum::<usize>(),
            groups.len(),
            stage_budget
        );
        // The next BSP build requires strict convex polygons.
        // Do not insert collinear vertices here; final mesh preparation repairs seams.
    }
    Ok(groups.into_iter().flatten().collect())
}

// Keep each classifier tied to the original brush. To classify an incoming
// face against the accumulated solid, the last operation covering it wins.
struct Operand {
    bounds: super::csg::Bounds,
    tree: Box<super::tree::Node>,
    operation: Operation,
}
impl Operand {
    fn new(
        p: &[Polygon],
        operation: Operation,
        epsilon: f64,
        budget: &mut usize,
    ) -> Result<Self, &'static str> {
        Ok(Self {
            bounds: super::csg::Bounds::of(p),
            tree: super::tree::build(p.to_vec(), epsilon, 128, budget)?.ok_or("empty operand")?,
            operation,
        })
    }
}
fn select_history(
    mut pending: Vec<Polygon>,
    history: &[Operand],
    inside: bool,
    reverse_bias: bool,
    epsilon: f64,
    budget: &mut usize,
) -> Result<Vec<Polygon>, &'static str> {
    let mut kept = Vec::new();
    for brush in history.iter().rev() {
        if pending.is_empty() {
            break;
        }
        let decisive_inside = brush.operation != Operation::Intersect;
        let result = brush.operation == Operation::Union;
        let mut next = Vec::new();
        for p in pending {
            *budget = budget.checked_sub(1).ok_or("history budget exceeded")?;
            if brush
                .bounds
                .separated(&super::csg::Bounds::of(std::slice::from_ref(&p)), epsilon)
            {
                if decisive_inside {
                    next.push(p);
                } else if result == inside {
                    kept.push(p);
                }
                continue;
            }
            if result == inside {
                if brush.tree.select(
                    p.clone(),
                    epsilon,
                    budget,
                    decisive_inside,
                    reverse_bias,
                    &mut kept,
                )? {
                    continue;
                }
            }
            brush.tree.select(
                p,
                epsilon,
                budget,
                !decisive_inside,
                reverse_bias,
                &mut next,
            )?;
        }
        pending = next;
    }
    if !inside {
        kept.extend(pending);
    }
    Ok(kept)
}
fn apply_operand(
    old: Vec<Polygon>,
    new: Vec<Polygon>,
    brush: &Operand,
    history: &[Operand],
    epsilon: f64,
    budget: &mut usize,
) -> Result<Vec<Polygon>, &'static str> {
    let op = brush.operation;
    if old.is_empty() {
        return Ok(if op == Operation::Union {
            new
        } else {
            Vec::new()
        });
    }
    let mut out = Vec::new();
    for p in old {
        if brush
            .bounds
            .separated(&super::csg::Bounds::of(std::slice::from_ref(&p)), epsilon)
        {
            if op != Operation::Intersect {
                out.push(p);
            }
        } else {
            brush.tree.select(
                p,
                epsilon,
                budget,
                op == Operation::Intersect,
                op != Operation::Union,
                &mut out,
            )?;
        }
    }
    let inside = op != Operation::Union;
    let new = select_history(new, history, inside, false, epsilon, budget)?;
    let mut new = select_history(new, history, inside, true, epsilon, budget)?;
    if op == Operation::Subtract {
        for p in &mut new {
            p.flip();
        }
    }
    out.extend(new);
    super::csg::finish_fragments(out, epsilon, budget)
}

#[cfg(test)]
mod tests {
    use super::super::polygon::Surface;
    use super::*;
    fn cube(id: i32, order_index: usize) -> Brush {
        let v = [
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [1., 1., 1.],
            [0., 1., 1.],
        ];
        let faces = [
            ([0, 3, 2, 1], [0., 0., -1.]),
            ([4, 5, 6, 7], [0., 0., 1.]),
            ([0, 1, 5, 4], [0., -1., 0.]),
            ([3, 7, 6, 2], [0., 1., 0.]),
            ([0, 4, 7, 3], [-1., 0., 0.]),
            ([1, 2, 6, 5], [1., 0., 0.]),
        ];
        Brush {
            source_ref: id,
            order_index,
            raw_operation: None,
            polygons: faces
                .into_iter()
                .enumerate()
                .map(|(i, (ids, normal))| Polygon {
                    vertices: ids.map(|j| v[j]).to_vec(),
                    surface: Surface {
                        brush_ref: id,
                        polygon_index: i as u32,
                        material_ref: -id,
                        flags: 0,
                        base: [0.; 3],
                        normal,
                        texture_u: [1., 0., 0.],
                        texture_v: [0., 1., 0.],
                    },
                })
                .collect(),
        }
    }
    #[test]
    fn ordered_occupancy_queries() {
        let a = cube(1, 0);
        let b = cube(2, 1);
        let identity = Affine::scale([1.; 3]).unwrap();
        let shifted = Affine {
            linear: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            translation: [0.5, 0., 0.],
        };
        for (operation, expected) in [
            (Operation::Union, [true, true, true]),
            (Operation::Subtract, [true, false, false]),
            (Operation::Intersect, [false, true, false]),
        ] {
            let entries = [
                ResolvedBrush {
                    brush: &a,
                    operation: Operation::Union,
                    transform: &identity,
                },
                ResolvedBrush {
                    brush: &b,
                    operation,
                    transform: &shifted,
                },
            ];
            let mut budget = 100000;
            let q = Occupancy::new(&entries, 1e-8, &mut budget).unwrap();
            for (x, want) in [0.25, 0.75, 1.25].into_iter().zip(expected) {
                assert_eq!(
                    q.query([x, 0.5, 0.5], 1e-8, &mut budget).unwrap(),
                    Some(want)
                );
            }
        }
    }
    #[test]
    fn nearby_additions_and_cuts_retain_distinct_boundaries() {
        use Operation::{Subtract, Union};
        let brushes = [cube(1, 0), cube(2, 1), cube(3, 2)];
        let block = Affine::scale([4.; 3]).unwrap();
        let left = Affine {
            linear: Affine::scale([1.; 3]).unwrap().linear,
            translation: [1.; 3],
        };
        for op in [Union, Subtract] {
            for gap in [0., 0.000000948, 0.001240234375] {
                let right = Affine {
                    linear: left.linear,
                    translation: [2. + gap, 1., 1.],
                };
                let mut entries = vec![];
                if op == Subtract {
                    entries.push(ResolvedBrush {
                        brush: &brushes[0],
                        transform: &block,
                        operation: Union,
                    });
                }
                for (brush, transform) in [(&brushes[1], &left), (&brushes[2], &right)] {
                    entries.push(ResolvedBrush {
                        brush,
                        transform,
                        operation: op,
                    });
                }
                let polys = rebuild(&entries, 1e-8, 1_000_000).unwrap();
                let facing = polys
                    .iter()
                    .filter(|p| {
                        matches!(
                            (p.surface.brush_ref, p.surface.polygon_index),
                            (2, 5) | (3, 4)
                        )
                    })
                    .count();
                assert_eq!(facing, if gap == 0. { 0 } else { 2 });
                if gap > 0. {
                    let mut budget = 100_000;
                    let history = Occupancy::new(&entries, 1e-8, &mut budget).unwrap();
                    for (x, inside) in [
                        (1.995, op == Union),
                        (2. + gap / 2., op == Subtract),
                        (2.005, op == Union),
                    ] {
                        assert_eq!(
                            history.query([x, 1.5, 1.5], 1e-8, &mut budget).unwrap(),
                            Some(inside)
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn tapered_slit_keeps_its_four_incident_faces() {
        use super::super::{material::source_uv, mixed};
        let a = cube(1, 0);
        let b = cube(2, 1);
        let identity = Affine::scale([1.; 3]).unwrap();
        let gap = 1. / 64.;
        let skew = Affine {
            linear: [[1., 0., 0.], [0., 1., -gap], [0., 0., 1.]],
            translation: [0., 1. + gap, 0.],
        };
        let pair = [
            ResolvedBrush {
                brush: &a,
                operation: Operation::Union,
                transform: &identity,
            },
            ResolvedBrush {
                brush: &b,
                operation: Operation::Union,
                transform: &skew,
            },
        ];
        let epsilon = 1e-8;
        let polys = rebuild(&pair, epsilon, 100_000).unwrap();
        let p0 = [0., 1., 1.];
        let p1 = [1., 1., 1.];
        let mut forward = 0;
        let mut backward = 0;
        for p in &polys {
            let source = if p.surface.brush_ref == 1 { &a } else { &b };
            let transform = if p.surface.brush_ref == 1 {
                &identity
            } else {
                &skew
            };
            let original = &source.polygons[p.surface.polygon_index as usize];
            assert_eq!(p.surface, transform.polygon(original).unwrap().surface);
            for &v in &original.vertices {
                assert_eq!(
                    source_uv(&p.surface, transform.point(v).unwrap()),
                    source_uv(&original.surface, v)
                );
            }
            for (j, &v) in p.vertices.iter().enumerate() {
                let w = p.vertices[(j + 1) % p.vertices.len()];
                forward += usize::from(v == p0 && w == p1);
                backward += usize::from(v == p1 && w == p0);
            }
        }
        assert_eq!((forward, backward), (2, 2));
        assert!((super::super::repair::signed_volume(&polys).unwrap() - 2.).abs() < epsilon);
        assert!(!super::super::csg::validate_closed_edges(&polys, epsilon));
        assert_eq!(
            mixed::compile_with_repair(
                &pair,
                &[mixed::Role::Solid; 2],
                epsilon,
                100_000,
                100_000,
                true
            )
            .err(),
            Some("nonmanifold rebuilt boundary")
        );
        // A later enclosing union removes the contact from the final exterior.
        let cover = cube(3, 2);
        let outer = Affine::scale([1., 3., 1.]).unwrap();
        let [first, second] = pair;
        let filled = [
            first,
            second,
            ResolvedBrush {
                brush: &cover,
                operation: Operation::Union,
                transform: &outer,
            },
        ];
        assert!(
            mixed::compile_with_repair(
                &filled,
                &[mixed::Role::Solid; 3],
                epsilon,
                100_000,
                100_000,
                true
            )
            .is_ok()
        );
    }
    #[test]
    fn bounded_fill_subtraction_order_and_shared_cap() {
        use super::super::repair::signed_volume;
        use Operation::{Subtract, Union};
        // An explicit finite block models solid surroundings for this test only.
        let block = Affine::scale([8.; 3]).unwrap();
        let upper = Affine {
            linear: Affine::scale([4., 4., 2.]).unwrap().linear,
            translation: [2., 2., 4.],
        };
        let lower = Affine {
            linear: upper.linear,
            translation: [2.; 3],
        };
        let insert = Affine {
            linear: Affine::scale([1.; 3]).unwrap().linear,
            translation: [3., 3., 4.5],
        };
        let brushes = [cube(1, 0), cube(2, 1), cube(3, 2), cube(4, 3)];
        let fill = (&block, Union);
        let cut = (&upper, Subtract);
        let adjacent = (&lower, Subtract);
        let add = (&insert, Union);
        for (steps, volume, states) in [
            (vec![fill, cut], 480., [true, false, false]),
            (vec![fill, cut, adjacent], 448., [false, false, false]),
            (vec![fill, cut, add, adjacent], 449., [false, false, true]),
            (vec![fill, add, cut, adjacent], 448., [false, false, false]),
            (vec![cut, add, adjacent], 1., [false, false, true]),
        ] {
            let seq: Vec<_> = brushes
                .iter()
                .zip(steps)
                .map(|(brush, (transform, operation))| ResolvedBrush {
                    brush,
                    transform,
                    operation,
                })
                .collect();
            let polys = rebuild(&seq, 1e-8, 1_000_000).unwrap();
            assert!((signed_volume(&polys).unwrap() - volume).abs() < 1e-8);
            let seam = polys.iter().any(|p| p.vertices.iter().all(|v| v[2] == 4.));
            assert_eq!(seam, seq.len() == 2);
            let mut budget = 100_000;
            let occupancy = Occupancy::new(&seq, 1e-8, &mut budget).unwrap();
            let points = [[3., 3., 3.], [5., 5., 5.], [3.5, 3.5, 5.]];
            for (point, expected) in points.into_iter().zip(states) {
                assert_eq!(
                    occupancy.query(point, 1e-8, &mut budget).unwrap(),
                    Some(expected)
                );
            }
            assert_eq!(
                occupancy.query([1.; 3], 1e-8, &mut budget).unwrap(),
                Some(volume > 1.)
            );
        }
    }
    #[test]
    fn isolated_subtractions_leave_no_shell_around_later_union() {
        let brushes = [cube(1, 0), cube(2, 1), cube(3, 2), cube(4, 3)];
        let identity = Affine::scale([1.; 3]).unwrap();
        let upper = Affine {
            linear: identity.linear,
            translation: [3., 0., 1.],
        };
        let inner = Affine {
            linear: Affine::scale([0.5; 3]).unwrap().linear,
            translation: [3.25, 0.25, 1.25],
        };
        let lower = Affine {
            linear: identity.linear,
            translation: [3., 0., 0.],
        };
        let seq = [
            (&identity, Operation::Union),
            (&upper, Operation::Subtract),
            (&inner, Operation::Union),
            (&lower, Operation::Subtract),
        ];
        let resolved: Vec<_> = brushes
            .iter()
            .zip(seq)
            .map(|(brush, (transform, operation))| ResolvedBrush {
                brush,
                transform,
                operation,
            })
            .collect();
        rebuild_observed(&resolved, 1e-8, 100000, |step, _, groups| {
            let owners: Vec<_> = groups
                .iter()
                .flatten()
                .map(|p| p.surface.brush_ref)
                .collect();
            let mut expected = vec![1; 6];
            if step >= 3 {
                expected.extend([3; 6]);
            }
            assert_eq!(owners, expected);
            Ok(())
        })
        .unwrap();
    }
    #[test]
    fn disjoint_groups_and_bridge() {
        let a = cube(1, 0);
        let b = cube(2, 1);
        let c = cube(3, 2);
        let identity = Affine::scale([1.; 3]).unwrap();
        let far = Affine {
            linear: identity.linear,
            translation: [3., 0., 0.],
        };
        let bridge = Affine {
            linear: [[4., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            translation: [0.; 3],
        };
        for (op, want) in [
            (Operation::Union, 4.),
            (Operation::Subtract, 0.),
            (Operation::Intersect, 2.),
        ] {
            let seq = [
                ResolvedBrush {
                    brush: &a,
                    operation: Operation::Union,
                    transform: &identity,
                },
                ResolvedBrush {
                    brush: &b,
                    operation: Operation::Union,
                    transform: &far,
                },
                ResolvedBrush {
                    brush: &c,
                    operation: op,
                    transform: &bridge,
                },
            ];
            let out = rebuild(&seq, 1e-8, 1000000).unwrap();
            let volume = if out.is_empty() {
                0.
            } else {
                super::super::repair::signed_volume(&out).unwrap()
            };
            assert!((volume - want).abs() < 1e-8, "{op:?}: {volume}");
        }
    }
    #[test]
    fn history_respects_disjoint_intersection_and_later_union() {
        let a = cube(1, 0);
        let b = cube(2, 1);
        let c = cube(3, 2);
        let d = cube(4, 3);
        let identity = Affine::scale([1.; 3]).unwrap();
        let far = Affine {
            linear: identity.linear,
            translation: [3., 0., 0.],
        };
        let half = Affine {
            linear: identity.linear,
            translation: [0.5, 0., 0.],
        };
        let seq = [
            ResolvedBrush {
                brush: &a,
                operation: Operation::Union,
                transform: &identity,
            },
            ResolvedBrush {
                brush: &b,
                operation: Operation::Intersect,
                transform: &far,
            },
            ResolvedBrush {
                brush: &c,
                operation: Operation::Union,
                transform: &identity,
            },
            ResolvedBrush {
                brush: &d,
                operation: Operation::Subtract,
                transform: &half,
            },
        ];
        let out = rebuild(&seq, 1e-8, 1000000).unwrap();
        assert!((super::super::repair::signed_volume(&out).unwrap() - 0.5).abs() < 1e-8);
    }
    #[test]
    fn resume_matches_uninterrupted() {
        let a = cube(1, 0);
        let b = cube(2, 1);
        let identity = Affine::scale([1.; 3]).unwrap();
        let moved = Affine {
            linear: identity.linear,
            translation: [0.5, 0., 0.],
        };
        let seq = [
            ResolvedBrush {
                brush: &a,
                operation: Operation::Union,
                transform: &identity,
            },
            ResolvedBrush {
                brush: &b,
                operation: Operation::Subtract,
                transform: &moved,
            },
        ];
        let mut saved = None;
        let expected = rebuild_observed(&seq, 1e-8, 100000, |step, remaining, groups| {
            if step == 1 {
                saved = Some(super::super::checkpoint::Checkpoint {
                    identity: [3; 32],
                    step: 1,
                    remaining: remaining as u32,
                    groups: groups.to_vec(),
                });
            }
            Ok(())
        })
        .unwrap();
        let bytes = super::super::checkpoint::encode(&saved.unwrap()).unwrap();
        let checkpoint = super::super::checkpoint::decode(&bytes, [3; 32]).unwrap();
        let actual =
            rebuild_resume(&seq, 1e-8, 100000, Some(checkpoint), |_, _, _| Ok(())).unwrap();
        assert_eq!(actual, expected);
    }
    #[test]
    fn observer_reports_only_completed_steps() {
        let a = cube(1, 0);
        let b = cube(2, 1);
        let identity = Affine::scale([1.; 3]).unwrap();
        let seq = [
            ResolvedBrush {
                brush: &a,
                operation: Operation::Union,
                transform: &identity,
            },
            ResolvedBrush {
                brush: &b,
                operation: Operation::Subtract,
                transform: &identity,
            },
        ];
        let mut steps = Vec::new();
        let out = rebuild_observed(&seq, 1e-8, 100000, |step, _, groups| {
            steps.push((step, groups.len()));
            Ok(())
        })
        .unwrap();
        assert!(out.is_empty());
        assert_eq!(steps, vec![(1, 1), (2, 0)]);
        assert!(
            rebuild_observed(&seq, 1e-8, 100000, |_, _, _| Err("checkpoint write failed")).is_err()
        );
    }
    #[test]
    fn rebuild_order_and_edit() {
        let a = cube(1, 0);
        let b = cube(2, 1);
        let identity = Affine::scale([1.; 3]).unwrap();
        let moved = Affine {
            linear: identity.linear,
            translation: [0.5, 0., 0.],
        };
        let sequence = [
            ResolvedBrush {
                brush: &a,
                operation: Operation::Union,
                transform: &identity,
            },
            ResolvedBrush {
                brush: &b,
                operation: Operation::Subtract,
                transform: &moved,
            },
        ];
        let out = rebuild(&sequence, 1e-8, 100000).unwrap();
        assert!(!out.is_empty());
        assert!(rebuild(&sequence, 1e-8, 24).is_err());
        assert!(super::super::mesh::prepare_solid_meshes(&out, 1e-8, None, 100000).is_ok());
        assert!(
            rebuild(
                &[
                    ResolvedBrush {
                        brush: &b,
                        operation: Operation::Union,
                        transform: &identity
                    },
                    ResolvedBrush {
                        brush: &a,
                        operation: Operation::Union,
                        transform: &identity
                    }
                ],
                1e-8,
                100000
            )
            .is_err()
        );
        assert_eq!(a.polygons[0].vertices[0], [0.; 3]);
    }
}

#[cfg(test)]
#[test]
fn separated_groups_preserve_ordered_boolean_semantics() {
    use super::csg::Operation;
    // The existing cube tests exercise the common rebuild path; verify disjoint
    // bounds directly with a minimal pair of polygons.
    let mk = |x: f64| Polygon {
        vertices: vec![[x, 0., 0.], [x + 1., 0., 0.], [x, 1., 0.]],
        surface: super::polygon::Surface {
            brush_ref: 1,
            polygon_index: 0,
            material_ref: 0,
            flags: 0,
            base: [0.; 3],
            normal: [0., 0., 1.],
            texture_u: [1., 0., 0.],
            texture_v: [0., 1., 0.],
        },
    };
    assert!(super::csg::separated_bounds(&[mk(0.)], &[mk(2.)], 1e-8));
    assert!(!super::csg::separated_bounds(&[mk(0.)], &[mk(1.)], 1e-8));
}

/// Independent point queries against prepared source operands, in CSG order.
pub(super) struct Occupancy {
    history: Vec<Operand>,
}
impl Occupancy {
    pub(super) fn new(
        brushes: &[ResolvedBrush<'_>],
        epsilon: f64,
        budget: &mut usize,
    ) -> Result<Self, &'static str> {
        let mut history = Vec::new();
        for b in brushes {
            let p = b.brush.transformed(b.transform, epsilon)?;
            history.push(Operand::new(&p, b.operation, epsilon, budget)?);
        }
        Ok(Self { history })
    }
    pub(super) fn query(
        &self,
        p: [f64; 3],
        epsilon: f64,
        budget: &mut usize,
    ) -> Result<Option<bool>, &'static str> {
        let mut state = Some(false);
        for b in &self.history {
            let inside = b.tree.contains_point(p, epsilon, budget)?;
            state = match (b.operation, state, inside) {
                (Operation::Union, Some(true), _) | (Operation::Union, _, Some(true)) => Some(true),
                (Operation::Union, Some(false), Some(false)) => Some(false),
                (Operation::Subtract, Some(false), _) | (Operation::Subtract, _, Some(true)) => {
                    Some(false)
                }
                (Operation::Subtract, s, Some(false)) => s,
                (Operation::Intersect, Some(false), _) | (Operation::Intersect, _, Some(false)) => {
                    Some(false)
                }
                (Operation::Intersect, s, Some(true)) => s,
                _ => None,
            };
        }
        Ok(state)
    }
}
