{-# LANGUAGE GADTs #-}
{-# LANGUAGE KindSignatures #-}

-- | An expression language where the TYPE of an expression tells you what it computes.
--
-- With an ordinary data type you can build @Add (BoolE True) (IntE 1)@ and only find out at
-- run time that it makes no sense.  With a GADT (generalized algebraic data type) each
-- constructor states its own result type, so the compiler rejects nonsense:
--
-- > Add (BoolE True) (IntE 1)   -- type error, at compile time
module Typed
  ( Expr (..)
  , eval
  , pretty
  , size
  , optimize
  ) where

import Data.Kind (Type)

-- | @Expr a@ is an expression that computes an @a@.
data Expr :: Type -> Type where
  IntE :: Int -> Expr Int
  BoolE :: Bool -> Expr Bool
  Add :: Expr Int -> Expr Int -> Expr Int
  Mul :: Expr Int -> Expr Int -> Expr Int
  Less :: Expr Int -> Expr Int -> Expr Bool
  Equal :: Expr Int -> Expr Int -> Expr Bool
  Not :: Expr Bool -> Expr Bool
  If :: Expr Bool -> Expr a -> Expr a -> Expr a
  Pair :: Expr a -> Expr b -> Expr (a, b)
  Fst :: Expr (a, b) -> Expr a
  Snd :: Expr (a, b) -> Expr b

-- | The evaluator.  Its type, @Expr a -> a@, is the whole specification: an @Expr Int@
-- gives an @Int@, an @Expr Bool@ a @Bool@, and there is no error case, because there is no
-- way to build an expression that needs one.  (Division by zero would break this, which
-- is why there is no @Div@; try adding one.)
eval :: Expr a -> a
eval (IntE n) = n
eval (BoolE b) = b
eval (Add a b) = eval a + eval b
eval (Mul a b) = eval a * eval b
eval (Less a b) = eval a < eval b
eval (Equal a b) = eval a == eval b
eval (Not b) = not (eval b)
eval (If c t e) = if eval c then eval t else eval e
eval (Pair a b) = (eval a, eval b)
eval (Fst p) = fst (eval p)
eval (Snd p) = snd (eval p)

pretty :: Expr a -> String
pretty (IntE n) = show n
pretty (BoolE b) = if b then "true" else "false"
pretty (Add a b) = "(" ++ pretty a ++ " + " ++ pretty b ++ ")"
pretty (Mul a b) = "(" ++ pretty a ++ " * " ++ pretty b ++ ")"
pretty (Less a b) = "(" ++ pretty a ++ " < " ++ pretty b ++ ")"
pretty (Equal a b) = "(" ++ pretty a ++ " == " ++ pretty b ++ ")"
pretty (Not b) = "!" ++ pretty b
pretty (If c t e) = "if " ++ pretty c ++ " then " ++ pretty t ++ " else " ++ pretty e
pretty (Pair a b) = "<" ++ pretty a ++ ", " ++ pretty b ++ ">"
pretty (Fst p) = "fst " ++ pretty p
pretty (Snd p) = "snd " ++ pretty p

-- | Number of nodes.  A function over ALL expressions can ignore the type index.
size :: Expr a -> Int
size (IntE _) = 1
size (BoolE _) = 1
size (Add a b) = 1 + size a + size b
size (Mul a b) = 1 + size a + size b
size (Less a b) = 1 + size a + size b
size (Equal a b) = 1 + size a + size b
size (Not b) = 1 + size b
size (If c t e) = 1 + size c + size t + size e
size (Pair a b) = 1 + size a + size b
size (Fst p) = 1 + size p
size (Snd p) = 1 + size p

-- | A type-preserving rewrite: the result type is the same @a@, so the compiler checks
-- that no rule changes the meaning's type (e.g. @If@ with a known condition keeps its branch).
optimize :: Expr a -> Expr a
optimize (Add a b) = case (optimize a, optimize b) of
  (IntE 0, y) -> y
  (x, IntE 0) -> x
  (IntE x, IntE y) -> IntE (x + y)
  (x, y) -> Add x y
optimize (Mul a b) = case (optimize a, optimize b) of
  (IntE 1, y) -> y
  (x, IntE 1) -> x
  (IntE 0, _) -> IntE 0
  (_, IntE 0) -> IntE 0
  (IntE x, IntE y) -> IntE (x * y)
  (x, y) -> Mul x y
optimize (If c t e) = case optimize c of
  BoolE True -> optimize t
  BoolE False -> optimize e
  c' -> If c' (optimize t) (optimize e)
optimize (Not b) = case optimize b of
  BoolE v -> BoolE (not v)
  Not x -> x
  b' -> Not b'
optimize (Less a b) = Less (optimize a) (optimize b)
optimize (Equal a b) = Equal (optimize a) (optimize b)
optimize (Pair a b) = Pair (optimize a) (optimize b)
optimize (Fst p) = case optimize p of
  Pair a _ -> a
  p' -> Fst p'
optimize (Snd p) = case optimize p of
  Pair _ b -> b
  p' -> Snd p'
optimize e = e
