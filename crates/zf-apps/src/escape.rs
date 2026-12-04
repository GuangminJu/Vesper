use rand::Rng;
use std::collections::VecDeque;
use zf_core::Result;

#[derive(Debug, Clone)]
pub struct Maze {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Vec<bool>>,
}

impl Maze {
    pub fn generate(width: usize, height: usize) -> Result<Self> {
        if width < 3 || height < 3 {
            return Err(zf_core::Error::InvalidRequest(
                "maze must be at least 3x3".into(),
            ));
        }
        let mut rng = rand::rng();
        let mut cells = vec![vec![true; width]; height];
        let mut stack = vec![(1_usize, 1_usize)];
        cells[1][1] = false;
        while let Some((row, col)) = stack.pop() {
            let mut options = Vec::new();
            for (dr, dc) in [(-2, 0), (2, 0), (0, -2), (0, 2)] {
                let nr = row as i32 + dr;
                let nc = col as i32 + dc;
                if nr > 0
                    && nc > 0
                    && nr < height as i32 - 1
                    && nc < width as i32 - 1
                    && cells[nr as usize][nc as usize]
                {
                    options.push((nr as usize, nc as usize));
                }
            }
            if options.is_empty() {
                continue;
            }
            let index = rng.random_range(0..options.len());
            let (nr, nc) = options[index];
            cells[(row + nr) / 2][(col + nc) / 2] = false;
            cells[nr][nc] = false;
            stack.push((row, col));
            stack.push((nr, nc));
        }
        cells[1][1] = false;
        cells[height - 2][width - 2] = false;
        Ok(Self {
            width,
            height,
            cells,
        })
    }
}

pub fn solve_maze(maze: &Maze) -> Option<Vec<(usize, usize)>> {
    let start = (1, 1);
    let goal = (maze.height - 2, maze.width - 2);
    let mut queue = VecDeque::from([start]);
    let mut previous = std::collections::HashMap::from([(start, start)]);
    while let Some((mut row, mut col)) = queue.pop_front() {
        if (row, col) == goal {
            let mut path = vec![(row, col)];
            while let Some(parent) = previous.get(&(row, col)) {
                if *parent == (row, col) {
                    break;
                }
                path.push(*parent);
                (row, col) = *parent;
            }
            path.reverse();
            return Some(path);
        }
        for (dr, dc) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let nr = row as i32 + dr;
            let nc = col as i32 + dc;
            if nr <= 0 || nc <= 0 || nr >= maze.height as i32 - 1 || nc >= maze.width as i32 - 1 {
                continue;
            }
            let next = (nr as usize, nc as usize);
            if !maze.cells[next.0][next.1] && !previous.contains_key(&next) {
                previous.insert(next, (row, col));
                queue.push_back(next);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_maze_is_solvable() {
        let maze = Maze::generate(15, 15).unwrap();
        assert!(solve_maze(&maze).is_some());
    }
}
