//! The body of one function inside another (crate doc, "Regions").

use std::collections::HashMap;

use crate::image::Image;
use crate::model::*;
use crate::search::first_writers;
use crate::wire::{moved, Counts, List, Places};

/// The innermost of `regions` that `block` is in, by its place.
fn innermost(regions: &[Region], block: BlockId) -> Option<usize> {
    let holding = regions.iter().enumerate().filter(|(_, x)| x.holds(block));
    holding.min_by_key(|(_, x)| x.count).map(|(at, _)| at)
}

/// Where control can go after `block` of a function with these regions, when
/// the end of each block goes to its `targets`. The call at the end of a block
/// starts any of its regions or none, and so does the end of one of them.
pub fn after(
    regions: &[Region],
    block: BlockId,
    targets: impl Fn(BlockId) -> Vec<BlockId>,
) -> Vec<BlockId> {
    let starts = |at| regions.iter().filter(move |x| x.at == at).map(|x| x.first);
    let mut out = targets(block);
    if let (true, Some(region)) = (out.is_empty(), innermost(regions, block)) {
        let at = regions[region].at;
        out = targets(at);
        out.extend(starts(at));
    }
    out.extend(starts(block));
    out
}

impl Region {
    pub fn holds(&self, block: BlockId) -> bool {
        let from = block.0.checked_sub(self.first.0);
        from.is_some_and(|x| x < self.count)
    }
}

impl Func {
    /// The region that `block` is in, by its place in `regions`. Of a region in
    /// another it is the inner one.
    pub fn region_of(&self, block: BlockId) -> Option<usize> {
        innermost(&self.regions, block)
    }

    /// The blocks of the function itself, or those of one of its regions. A
    /// region inside is no part of either.
    pub fn blocks_of(&self, region: Option<usize>) -> impl Iterator<Item = (BlockId, &Block)> {
        let blocks = self.blocks.iter().zip(0..).map(|(x, at)| (BlockId(at), x));
        blocks.filter(move |(at, _)| self.regions.is_empty() || self.region_of(*at) == region)
    }

    /// Where control can go after `block`.
    pub fn after(&self, block: BlockId) -> Vec<BlockId> {
        after(&self.regions, block, |at| {
            let block = self.blocks.get(at.0 as usize);
            match block.and_then(|x| x.term.as_ref()) {
                Some(Term::Jump(jump)) => vec![jump.target],
                Some(Term::Branch(branch)) => vec![branch.if_true, branch.if_false],
                Some(Term::Return(_)) | None => Vec::new(),
            }
        })
    }
}

/// A function to make a region of.
pub struct Taken {
    /// The block whose last instruction calls it.
    pub at: BlockId,
    /// What makes its value.
    pub value: FuncValue,
    /// The temporaries of the function that are given the parts of its last
    /// argument in the place of its parameter ([`Region::pair`]).
    pub pair: Option<[Temp; 2]>,
}

/// Where the blocks of each function are.
#[derive(Default)]
pub struct Homes(HashMap<FuncId, (FuncId, usize)>);

impl Homes {
    /// The function whose blocks hold the body of `func`, and which region of
    /// it that is: itself and none for one that is no region.
    pub fn of(&self, func: FuncId) -> (FuncId, Option<usize>) {
        match self.0.get(&func) {
            Some(&(home, region)) => (home, Some(region)),
            None => (func, None),
        }
    }
}

impl Image {
    pub fn homes(&self) -> Homes {
        let mut homes = HashMap::new();
        for (func, at) in self.funcs.iter().zip(0..) {
            for (region, place) in func.regions.iter().enumerate() {
                homes.entry(place.func).or_insert((FuncId(at), region));
            }
        }
        Homes(homes)
    }

    /// How many entries each list has.
    pub(crate) fn counts(&self) -> Counts {
        Counts {
            strings: self.strings.len(),
            symbols: self.symbols.len(),
            tables: self.tables as usize,
            val_types: self.val_types.len(),
            types: self.types.len(),
            funcs: self.funcs.len(),
            instrs: 0,
        }
    }

    /// Makes regions of these functions. What makes the value of each is in
    /// `home`, a function of this image or one that is to be. Answers `home`
    /// with them, and for each what its temporaries are there.
    pub fn inline(
        &mut self,
        mut home: Func,
        calls: &[Taken],
    ) -> Result<(Func, Vec<Vec<Temp>>), String> {
        let counts = self.counts();
        let whole = |why: crate::DecodeError| why.to_string();
        let (mut types, mut blocks) = (home.types.to_vec(), home.blocks.to_vec());
        let mut regions = home.regions.to_vec();
        let mut named = Vec::new();
        for Taken { at, value, pair } in calls {
            let body = Func {
                defs: List::NIL,
                ..self[value.body].clone()
            };
            let taken = body.params.len().checked_sub(value.captures.len());
            let taken = taken.ok_or("a function of fewer parameters than captures")?;
            let next = home.next.0;
            let mut temps: Vec<u32> = (0..=body.next.0).map(|x| next + x).collect();
            temps[0] = Temp::NONE.0;
            for (param, capture) in body.params[taken..].iter().zip(value.captures.iter()) {
                let place = temps.get_mut(param.temp.0 as usize);
                *place.ok_or("a parameter that is no temporary")? = capture.0;
            }
            let first = blocks.len() as u32;
            let places = Places {
                blocks: (0..body.blocks.len() as u32).map(|x| first + x).collect(),
                temps,
                ..Places::default()
            };
            let body = moved(&body, counts, &places).map_err(whole)?;
            // What a debugger reads of the regions inside names the same
            // temporaries.
            for inner in &body.regions {
                let inner = inner.func.0 as usize;
                self.funcs[inner] = moved(&self.funcs[inner], counts, &places).map_err(whole)?;
            }
            let mut params: Vec<Temp> = body.params[..taken].iter().map(|x| x.temp).collect();
            if let Some(pair) = pair {
                params.pop();
                for part in pair {
                    let place = places.temps.get(part.0 as usize);
                    params.push(Temp(*place.ok_or("a part that is no temporary")?));
                }
            }
            regions.push(Region {
                func: value.body,
                at: *at,
                first: BlockId(first),
                count: body.blocks.len() as u32,
                params: params.into(),
                pair: pair.is_some(),
            });
            regions.extend(body.regions.iter().cloned());
            types.extend(body.types.iter().skip(1));
            blocks.extend(body.blocks.iter().cloned());
            home.next = Temp(types.len() as u32 - 1);
            self.funcs[value.body.0 as usize] = Func {
                next: Temp::NONE,
                types: List::NIL,
                blocks: List::NIL,
                regions: List::NIL,
                ..body
            };
            named.push(places.temps.into_iter().map(Temp).collect());
        }
        home.defs = first_writers(&blocks, types.len());
        home.types = types.into();
        home.blocks = blocks.into();
        home.regions = regions.into();
        Ok((home, named))
    }
}

/// The temporaries that an instruction reads and writes, each as often as it
/// names it.
pub fn temps(instr: &Instr) -> Vec<Temp> {
    use crate::wire::{Wire, Writer};
    let mut named = Writer::of_code();
    instr.write(&mut named);
    named.named.unwrap_or_default().temps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extend::tests::image;

    fn copies(pairs: &[(u32, u32)], term: Term) -> Block {
        let copy = |&(dst, src): &(u32, u32)| {
            Instr::Copy(Copy {
                pos: Pos::default(),
                dst: Temp(dst),
                src: Temp(src),
            })
        };
        Block {
            pos: Pos::default(),
            label: StrId(0),
            fault: None,
            instrs: pairs.iter().map(copy).collect::<Vec<_>>().into(),
            term: Some(term),
            stmts: List::NIL,
        }
    }

    fn returns(temp: u32) -> Term {
        Term::Return(Return {
            pos: Pos::default(),
            val: Temp(temp),
            has_val: true,
            ctl: Ctl::None,
        })
    }

    fn jumps(block: u32) -> Term {
        Term::Jump(Jump {
            pos: Pos::default(),
            target: BlockId(block),
        })
    }

    fn of(func: &Func, params: u32, next: u32, blocks: Vec<Block>) -> Func {
        let param = |temp| Param {
            sym: SymbolId(0),
            temp: Temp(temp),
            shape: ValShape::Iface,
        };
        Func {
            params: (1..=params).map(param).collect::<Vec<_>>().into(),
            next: Temp(next),
            types: vec![None; next as usize + 1].into(),
            blocks: blocks.into(),
            ..func.clone()
        }
    }

    fn value(body: u32, captures: &[u32]) -> FuncValue {
        FuncValue {
            pos: Pos::default(),
            dst: Temp(1),
            body: FuncId(body),
            captures: captures.iter().map(|x| Temp(*x)).collect::<Vec<_>>().into(),
            self_capture: false,
            keeps: false,
        }
    }

    fn taken(at: u32, value: FuncValue, pair: Option<[Temp; 2]>) -> Taken {
        let at = BlockId(at);
        Taken { at, value, pair }
    }

    /// Function 2 is a region of 1, which captures its own first temporary for
    /// it, and 1 is a region of 0.
    #[test]
    fn a_region_moves_with_the_function_that_it_is_in() {
        let mut image = image(0, &["a.home", "a.outer", "a.inner"]);
        let func = image.funcs[0].clone();
        // (element, captured)
        image.funcs[2] = of(&func, 2, 3, vec![copies(&[(3, 2)], returns(3))]);
        let outer = vec![copies(&[(3, 1)], jumps(1)), copies(&[], returns(3))];
        let outer = of(&func, 2, 3, outer);
        let (outer, named) = image
            .inline(outer, &[taken(0, value(2, &[1]), None)])
            .unwrap();
        // The parameter captured is the temporary that it is a copy of.
        assert_eq!(named, [[0, 4, 1, 6].map(Temp)]);
        assert_eq!(outer.next, Temp(6));
        assert!(image.funcs[2].blocks.is_empty());
        image.funcs[1] = outer;

        let home = of(
            &func,
            1,
            2,
            vec![copies(&[(2, 1)], jumps(1)), copies(&[], returns(2))],
        );
        let (home, _) = image
            .inline(home, &[taken(0, value(1, &[2]), None)])
            .unwrap();
        let places: Vec<(u32, u32, u32, u32, &[Temp])> = home
            .regions
            .iter()
            .map(|x| (x.func.0, x.at.0, x.first.0, x.count, &x.params[..]))
            .collect();
        let want: [(u32, u32, u32, u32, &[Temp]); 2] =
            [(1, 0, 2, 3, &[Temp(3)]), (2, 2, 4, 1, &[Temp(6)])];
        assert_eq!(places, want);
        let inner: Vec<Temp> = image.funcs[2].params.iter().map(|x| x.temp).collect();
        assert_eq!(inner, [Temp(6), Temp(3)]);
        // The inner region's copy reads what the outer one was given.
        assert_eq!(temps(&home.blocks[4].instrs[0]), [Temp(8), Temp(3)]);

        let blocks = |region| {
            home.blocks_of(region)
                .map(|(at, _)| at.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(blocks(None), [0, 1]);
        assert_eq!(blocks(Some(0)), [2, 3]);
        assert_eq!(blocks(Some(1)), [4]);
        let after = |at| {
            let mut out: Vec<u32> = home.after(BlockId(at)).iter().map(|x| x.0).collect();
            out.sort_unstable();
            out
        };
        // From the call to its region or past it, and the same from the end.
        assert_eq!(
            [0, 1, 2, 3, 4].map(after),
            [vec![1, 2], vec![], vec![3, 4], vec![1, 2], vec![3, 4]]
        );

        image.funcs[0] = home;
        let homes = image.homes();
        assert_eq!(homes.of(FuncId(0)), (FuncId(0), None));
        assert_eq!(homes.of(FuncId(2)), (FuncId(0), Some(1)));
    }

    /// Function 1 reads the first part of its element, and is given it.
    #[test]
    fn a_region_is_given_the_parts_of_a_pair() {
        let mut image = image(0, &["a.home", "a.body"]);
        let func = image.funcs[0].clone();
        // (state, element, captured), and a name for the first part.
        image.funcs[1] = of(&func, 3, 4, vec![copies(&[(4, 4)], returns(4))]);
        let home = of(&func, 1, 1, vec![copies(&[], returns(1))]);
        let parts = Some([Temp(4), Temp::NONE]);
        let (home, _) = image
            .inline(home, &[taken(0, value(1, &[1]), parts)])
            .unwrap();
        let region = &home.regions[0];
        assert!(region.pair);
        assert_eq!(region.params[..], [Temp(2), Temp(5), Temp::NONE]);
    }
}
