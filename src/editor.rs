use crate::board::{Board, INK, Id, Ink, Kind, Link, Node, Selection};
use anyhow::{Result, ensure};
use emath::{Pos2, Vec2};
use std::collections::VecDeque;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Group {
    Label(Id),
    Style(Id),
}

#[derive(Default)]
pub struct Editor {
    pub board: Board,
    pub selected: Selection,
    past: VecDeque<Board>,
    future: Vec<Board>,
    group: Option<Group>,
    copy: Option<Board>,
    paste_offset: f32,
}

impl Editor {
    pub fn only(&self) -> Option<Id> {
        if self.selected.len() == 1 {
            self.selected.first().copied()
        } else {
            None
        }
    }

    pub fn select(&mut self, id: Id) {
        self.selected = Selection::from([id]);
        self.finish_group();
    }

    pub fn finish_group(&mut self) {
        self.group = None;
    }

    pub fn change<T>(
        &mut self,
        group: Option<Group>,
        edit: impl FnOnce(&mut Board) -> T,
    ) -> Result<T> {
        let old = self.board.clone();
        let result = edit(&mut self.board);
        self.commit(old, group)?;
        Ok(result)
    }

    // A pointer drag keeps the original board until release; typing coalesces per field.
    pub fn commit(&mut self, old: Board, group: Option<Group>) -> Result<()> {
        if old == self.board {
            return Ok(());
        }
        if let Err(error) = self.board.validate() {
            self.board = old;
            return Err(error);
        }
        if group.is_none() || group != self.group {
            if self.past.len() >= 48 {
                self.past.pop_front();
            }
            self.past.push_back(old);
        }
        self.group = group;
        self.future.clear();
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.past.pop_back() {
            self.future
                .push(std::mem::replace(&mut self.board, previous));
            self.selected.clear();
            self.finish_group();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.future.pop() {
            self.past
                .push_back(std::mem::replace(&mut self.board, next));
            self.selected.clear();
            self.finish_group();
        }
    }

    pub fn add(&mut self, kind: Kind, at: Pos2) -> Result<()> {
        let id = self.board.next_id();
        self.change(None, |b| b.nodes.push(Node::new(id, kind, at)))?;
        self.select(id);
        Ok(())
    }

    pub fn draw(&mut self, stroke: Ink) -> Result<()> {
        let id = stroke.id;
        self.change(None, |b| b.ink.push(stroke))?;
        self.select(id);
        Ok(())
    }

    pub fn connect(&mut self, from: Id, to: Id, elbow: bool, arrow: bool) -> Result<()> {
        ensure!(from != to, "Choose a different destination shape");
        ensure!(
            !self
                .board
                .links
                .iter()
                .any(|e| (e.from, e.to) == (from, to)),
            "These shapes are already connected in that direction"
        );
        let id = self.board.next_id();
        self.change(None, |b| {
            b.links.push(Link {
                id,
                from,
                to,
                elbow,
                arrow,
                color: INK,
                caption: String::new(),
            })
        })?;
        self.select(id);
        Ok(())
    }

    pub fn delete(&mut self) -> Result<()> {
        let selected = self.selected.clone();
        self.change(None, |b| b.remove(&selected))?;
        self.selected.clear();
        Ok(())
    }

    pub fn copy(&mut self) -> Result<()> {
        let fragment = self.board.fragment(&self.selected);
        ensure!(
            !fragment.nodes.is_empty() || !fragment.ink.is_empty(),
            "Select shapes or ink. Include both ends to copy a connector."
        );
        self.copy = Some(fragment);
        self.paste_offset = 0.;
        Ok(())
    }

    pub fn can_paste(&self) -> bool {
        self.copy.is_some()
    }

    pub fn paste(&mut self) -> Result<()> {
        let Some(fragment) = self.copy.clone() else {
            return Ok(());
        };
        let offset = self.paste_offset + 20.;
        self.selected = self.change(None, |b| b.insert(fragment, Vec2::splat(offset)))?;
        self.paste_offset = offset;
        Ok(())
    }
}
