#![allow(unused_variables)]
#![allow(unused_assignments)]
#![allow(unreachable_patterns)]

use cozy_chess::*;
use crate::eval::score::*;
use crate::eval::eval_info::*;
use crate::eval::draw_oracle::*;

struct Evaluator<'a> {
	board: &'a Board,
	color: Color
}

impl Evaluator<'_> {
	fn new(board: &Board, color: Color) -> Evaluator {
		Evaluator {
			board: board,
			color: color
		}
	}

	//evaluates piece weights + PST with tapered eval
	fn eval(&self) -> i32 {
		let phase = self.calculate_phase();
		let mut sum = 0;

		for &piece in &Piece::ALL {
			let pieces = self.board.colors(self.color) & self.board.pieces(piece);

			for square in pieces {
				let square_idx = self.square_index(square);

				match piece {
					Piece::Pawn => {
						sum += PAWN.eval(phase);
						sum += P[square_idx].eval(phase);
					},
					Piece::Knight => {
						sum += KNIGHT.eval(phase);
						sum += N[square_idx].eval(phase);
					},
					Piece::Bishop => {
						sum += BISHOP.eval(phase);
						sum += B[square_idx].eval(phase);
					},
					Piece::Rook => {
						sum += ROOK.eval(phase);
						sum += R[square_idx].eval(phase);
					},
					Piece::Queen => {
						sum += QUEEN.eval(phase);
						sum += Q[square_idx].eval(phase);
					},
					Piece::King => {
						sum += K[square_idx].eval(phase);
					}
				}
			}
		}

		//load in extra calculations
		sum += self.connected_pawns(phase);
		sum += self.get_mobility(phase);
		sum += self.virtual_mobility(phase);
		sum += self.bishop_pair(phase);
		sum += self.passed_pawns(phase);
		sum += self.pawn_island(phase);
		sum += self.isolated_pawn(phase);
		sum += self.rook_files(phase);
		sum += self.king_on_risky_file(phase);
		sum += self.king_ring_attacks(phase);

		sum
	}

	fn get_mobility_weight(&self, piece: Piece) -> &[Score] {
		match piece {
			Piece::Pawn => &PAWN_MOBILITY,
			Piece::Knight => &KNIGHT_MOBILITY,
			Piece::Bishop => &BISHOP_MOBILITY,
			Piece::Rook => &ROOK_MOBILITY,
			Piece::Queen => &QUEEN_MOBILITY,
			Piece::King => &KING_MOBILITY
		}
	}

	fn king_on_risky_file(&self, phase: i32) -> i32 {
		let mut penalty = 0;

		let pawns = self.board.pieces(Piece::Pawn);
		let our_pawns = self.board.colors(self.color) & pawns;
		let our_king_file = self.board.king(self.color).file();

		if (pawns & our_king_file.bitboard()).is_empty() {
			penalty += KING_ON_OPEN_FILE.eval(phase);
		} else if (our_pawns & our_king_file.bitboard()).is_empty() {
			penalty += KING_ON_SEMI_OPEN_FILE.eval(phase);
		}

		penalty
	}

	fn connected_pawns(&self, phase: i32) -> i32 {
		let mut bonus = 0;
		let our_pawns = self.board.colors(self.color) & self.board.pieces(Piece::Pawn);

		for pawn in our_pawns {
			for supporting_location in get_pawn_attacks(pawn, !self.color) {
				if !(supporting_location.bitboard() & our_pawns).is_empty() {
					//we have one of our pawns on this square, supporting the checking pawn
					bonus += CONNECTED_PASSED_PAWN.eval(phase);
				}
			}
		}

		bonus
	}

	fn virtual_mobility(&self, phase: i32) -> i32 {
		let occupied = self.board.occupied();
		let my_king = self.board.king(self.color);

		let virtual_queen_moves = (get_bishop_moves(my_king, occupied) | get_rook_moves(my_king, occupied)) & !self.board.colors(self.color);
		let mobility = virtual_queen_moves.len();

		VIRTUAL_MOBILITY[mobility as usize].eval(phase)
	}

	fn get_mobility(&self, phase: i32) -> i32 {
        let mut score = 0;
        let our_pieces = self.board.colors(self.color);
        let occupied = self.board.occupied();

        for &piece in &Piece::ALL {
            let our_this_piece = our_pieces & self.board.pieces(piece);
            let mobility_weight = self.get_mobility_weight(piece);

            //Sum up number of moves that our pieces have that can have, including loud moves.
            for square in our_this_piece {
                let mut feasible_moves = BitBoard::EMPTY;

                match piece {
                    Piece::Pawn => {
                        feasible_moves |= get_pawn_quiets(square, self.color, occupied) | (get_pawn_attacks(square, self.color) & self.board.colors(!self.color));
                    },
                    Piece::Knight => {
                        feasible_moves |= get_knight_moves(square) & !our_pieces;
                    },
                    Piece::Bishop => {
                        feasible_moves |= get_bishop_moves(square, occupied) & !our_pieces;
                    },
                    Piece::Rook => {
                        feasible_moves |= get_rook_moves(square, occupied) & !our_pieces;
                    },
                    Piece::Queen => {
                        feasible_moves |= (get_bishop_moves(square, occupied) | get_rook_moves(square, occupied)) & !our_pieces;
                    },
                    Piece::King => {
                        feasible_moves |= get_king_moves(square) & !our_pieces;
                    }
                }

                score += mobility_weight[feasible_moves.len() as usize].eval(phase);
            }
        }

        score
    }

	fn rook_files(&self, phase: i32) -> i32 {
		let mut score = 0;
		let our_pieces = self.board.colors(self.color);
		let all_pawns = self.board.pieces(Piece::Pawn);
		let our_pawns = our_pieces & all_pawns;
		let our_rooks = our_pieces & self.board.pieces(Piece::Rook);

		for rook in our_rooks {
			let rook_file = rook.file().bitboard();

			//check if there are no pawns on the line our rook is at. if so, it is on open file. if there are only enemy pawns on it, it is on a semi-opem file.
			if (all_pawns & rook_file).is_empty() {
				//it is on an open file
				score += ROOK_OPEN_FILE_BONUS.eval(phase);
			} else if (our_pawns & rook_file).is_empty() {
				//it is on a semi open file
				score += ROOK_SEMI_FILE_BONUS.eval(phase);
			}
		}

		score
	}

	fn passed_pawns(&self, phase: i32) -> i32 {
		let mut score = 0;
		let all_pawns = self.board.pieces(Piece::Pawn);
		let our_pawns = all_pawns & self.board.colors(self.color);
		let enemy_pawns = all_pawns & self.board.colors(!self.color);
		let promo_rank = Rank::Eighth.relative_to(self.color);

		for pawn in our_pawns {
			let mut pawn_goal = Square::new(pawn.file(), promo_rank);
			let mut checking_file = get_between_rays(pawn, pawn_goal);
			let mut block_mask = checking_file;

			//use this handy dandy attack function to add files to the right and left of pawn
			for attack_location in get_pawn_attacks(pawn, self.color) {
				pawn_goal = Square::new(attack_location.file(), promo_rank);
				checking_file = get_between_rays(attack_location, pawn_goal); //check from the pawn

				//add file to the BB block mask
				block_mask |= checking_file | attack_location.bitboard();
			}

			//check to see if these three BB files contain enemy pawns in them && and if this is not a pawn island
			let passed = (enemy_pawns & block_mask).is_empty() && (our_pawns & get_between_rays(pawn, Square::new(pawn.file(), promo_rank))).is_empty();
			if passed {
				score += PASSED_PAWN_BONUS.eval(phase);
			}
		}

		score
	}

	fn pawn_island(&self, phase: i32) -> i32 {
		let mut penalty = 0;
		let all_pawns = self.board.pieces(Piece::Pawn);
		let our_pawns = all_pawns & self.board.colors(self.color);
		let promo_rank = Rank::Eighth.relative_to(self.color);

		for pawn in our_pawns {
			let pawn_goal = Square::new(pawn.file(), promo_rank);
			let block_mask = get_between_rays(pawn, pawn_goal);

			//check if there are any of our pawns ahead of us, blocking the way
			let is_island = !(our_pawns & block_mask).is_empty();
			if is_island {
				penalty += PAWN_ISLAND_PENALTY.eval(phase);
			}
		}

		penalty
	}

	fn isolated_pawn(&self, phase: i32) -> i32 {
		let mut penalty = 0;
		let all_pawns = self.board.pieces(Piece::Pawn);
		let our_pawns = all_pawns & self.board.colors(self.color);
		let beginning_rank = Rank::First.relative_to(self.color);
		let promo_rank = Rank::Eighth.relative_to(self.color);

		for pawn in our_pawns {
			let mut block_mask = BitBoard::EMPTY;

			for attack_location in get_pawn_attacks(pawn, self.color) {
				let pawn_start = Square::new(attack_location.file(), beginning_rank);
				let pawn_goal = Square::new(attack_location.file(), promo_rank);
				let checking_file = get_between_rays(pawn_start, pawn_goal); //check from the pawn's file's base

				block_mask |= checking_file;
			}

			//check to see if we have any supporting pawns on neighbouring files
			let is_isolated = (our_pawns & block_mask).is_empty();
			if is_isolated {
				penalty += PAWN_ISOLATION_PENALTY.eval(phase);
			}
		}

		penalty
	}

	fn bishop_pair(&self, phase: i32) -> i32 {
		let mut score = 0;
		if (self.board.pieces(Piece::Bishop) & self.board.colors(self.color)).len() >= 2 {
			score += BISHOP_PAIR_BONUS.eval(phase);
		}

		score
	}

	fn king_ring_attacks(&self, phase: i32) -> i32 {
		let mut sum = 0;

		let squares = &Square::ALL;
		let king_moves = get_king_moves(self.board.king(self.color));
		let blockers = self.board.occupied() & !king_moves;

		let mut count = 0;

		for &piece in &Piece::ALL {
			match piece {
				Piece::Pawn => {
					for sq in self.board.pieces(Piece::Pawn) & self.board.colors(!self.color) {
						count += (get_pawn_attacks(sq, !self.color) & king_moves).len();
					}
				},
				Piece::Knight => {
					for sq in self.board.pieces(Piece::Knight) & self.board.colors(!self.color) {
						count += (get_knight_moves(sq) & king_moves).len();
					}
				},
				Piece::Bishop => {
					for sq in self.board.pieces(Piece::Bishop) & self.board.colors(!self.color) {
						count += (get_bishop_moves(sq, blockers) & king_moves).len();
					}	
				},
				Piece::Rook => {
					for sq in self.board.pieces(Piece::Rook) & self.board.colors(!self.color) {
						count += (get_rook_moves(sq, blockers) & king_moves).len();
					}
				},
				Piece::Queen => {
					for sq in self.board.pieces(Piece::Queen) & self.board.colors(!self.color) {
						count += ((get_bishop_moves(sq, blockers) | get_rook_moves(sq, blockers)) & king_moves).len();
					}
				},
				Piece::King => {}
			}
		}

		KING_RING_ATTACKS[usize::min(count as usize, 14)].eval(phase)
	}

	fn calculate_phase(&self) -> i32 {
		let mut phase = Self::TOTAL_PIECE_PHASE;

		let pawns = self.board.pieces(Piece::Pawn);
		let knights = self.board.pieces(Piece::Knight);
		let bishops = self.board.pieces(Piece::Bishop);
		let rooks = self.board.pieces(Piece::Rook);
		let queens = self.board.pieces(Piece::Queen);

		phase -= pawns.len() as i32 * Self::PAWN_PHASE;
		phase -= knights.len() as i32 * Self::KNIGHT_PHASE;
		phase -= bishops.len() as i32 * Self::BISHOP_PHASE;
		phase -= rooks.len() as i32 * Self::ROOK_PHASE;
		phase -= queens.len() as i32 * Self::QUEEN_PHASE;

		phase = (phase * 256 + (Self::TOTAL_PIECE_PHASE / 2)) / Self::TOTAL_PIECE_PHASE;
	
		phase
	}

	fn square_index(&self, square: Square) -> usize {
		if self.color == Color::White {
			square as usize
		} else {
			//mirrors square
			square as usize ^ 0x38
		}
	}
}

impl Evaluator<'_> {
	const PAWN_PHASE: i32 = 0;
	const KNIGHT_PHASE: i32 = 1;
	const BISHOP_PHASE: i32 = 1;
	const ROOK_PHASE: i32 = 2;
	const QUEEN_PHASE: i32 = 4;
	const TOTAL_PIECE_PHASE: i32 = 24;
	const ORACLE_SCALE: i32 = 100;
}

//game phase used by the eval taper: 0 = all pieces on, 256 = no pieces left (pawns don't count)
pub fn game_phase(board: &Board) -> i32 {
	Evaluator::new(board, Color::White).calculate_phase()
}

pub fn evaluate(board: &Board) -> i32 {
	let mut eval = 0;

	let white_eval = Evaluator::new(board, Color::White);
	let black_eval = Evaluator::new(board, Color::Black);

	eval += white_eval.eval();
	eval -= black_eval.eval();

	//load in extra calculations
	let phase = white_eval.calculate_phase();
	if board.side_to_move() == Color::White {
		eval += TEMPO.eval(phase);
	} else {
		eval -= TEMPO.eval(phase);
	}

	if oracle_lookup(board) {
		//scale eval down in the case of a known draw
		eval /= Evaluator::ORACLE_SCALE;
	}

	if board.side_to_move() == Color::White {
		eval
	} else {
		-eval
	}
}