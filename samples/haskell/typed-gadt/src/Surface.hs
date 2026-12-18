{-# LANGUAGE ExistentialQuantification #-}
{-# LANGUAGE GADTs #-}
{-# LANGUAGE TypeOperators #-}

-- | Real programs do not arrive well-typed: they arrive as text or as a plain tree
-- ('Untyped').  'check' is the bridge.  It either explains what is wrong or hands over a
-- typed 'Expr' together with a /witness/ of its type; from there on, 'Typed.eval' is safe.
module Surface
  ( Untyped (..)
  , Ty (..)
  , Some (..)
  , check
  , run
  , Value (..)
  ) where

import Data.Type.Equality ((:~:) (..))
import Typed

-- | The loose tree, as a parser would produce it.
data Untyped
  = UInt Int
  | UBool Bool
  | UAdd Untyped Untyped
  | UMul Untyped Untyped
  | ULess Untyped Untyped
  | UEqual Untyped Untyped
  | UNot Untyped
  | UIf Untyped Untyped Untyped
  | UPair Untyped Untyped
  | UFst Untyped
  | USnd Untyped
  deriving (Show)

-- | A run-time description of a type, linked to the compile-time type @a@.
data Ty a where
  TInt :: Ty Int
  TBool :: Ty Bool
  TPair :: Ty a -> Ty b -> Ty (a, b)

showTy :: Ty a -> String
showTy TInt = "Int"
showTy TBool = "Bool"
showTy (TPair a b) = "(" ++ showTy a ++ ", " ++ showTy b ++ ")"

-- | Are two types the same?  If so, @Refl@ is the proof, and pattern matching on it tells
-- GHC that @a@ and @b@ are equal in that branch.
tyEq :: Ty a -> Ty b -> Maybe (a :~: b)
tyEq TInt TInt = Just Refl
tyEq TBool TBool = Just Refl
tyEq (TPair a b) (TPair c d) = do
  Refl <- tyEq a c
  Refl <- tyEq b d
  Just Refl
tyEq _ _ = Nothing

-- | "Some expression, of some type I can look up".
data Some = forall a. Some (Ty a) (Expr a)

-- | Type check.  Every @Right@ is a well-typed expression.
check :: Untyped -> Either String Some
check (UInt n) = Right (Some TInt (IntE n))
check (UBool b) = Right (Some TBool (BoolE b))
check (UAdd a b) = arith "+" Add a b
check (UMul a b) = arith "*" Mul a b
check (ULess a b) = compareInts "<" Less a b
check (UEqual a b) = compareInts "==" Equal a b
check (UNot a) = do
  e <- expect TBool a
  Right (Some TBool (Not e))
check (UIf c t e) = do
  c' <- expect TBool c
  Some tt t' <- check t
  Some te e' <- check e
  case tyEq tt te of
    Just Refl -> Right (Some tt (If c' t' e'))
    Nothing -> Left ("the branches of if have different types: " ++ showTy tt ++ " and " ++ showTy te)
check (UPair a b) = do
  Some ta a' <- check a
  Some tb b' <- check b
  Right (Some (TPair ta tb) (Pair a' b'))
check (UFst p) = do
  Some tp p' <- check p
  case tp of
    TPair ta _ -> Right (Some ta (Fst p'))
    _ -> Left ("fst needs a pair, not " ++ showTy tp)
check (USnd p) = do
  Some tp p' <- check p
  case tp of
    TPair _ tb -> Right (Some tb (Snd p'))
    _ -> Left ("snd needs a pair, not " ++ showTy tp)

-- | Check that a subtree has exactly the type @t@.
expect :: Ty t -> Untyped -> Either String (Expr t)
expect want u = do
  Some got e <- check u
  case tyEq got want of
    Just Refl -> Right e
    Nothing -> Left ("expected " ++ showTy want ++ " but found " ++ showTy got ++ " in " ++ show u)

arith :: String -> (Expr Int -> Expr Int -> Expr Int) -> Untyped -> Untyped -> Either String Some
arith _ con a b = do
  a' <- expect TInt a
  b' <- expect TInt b
  Right (Some TInt (con a' b'))

compareInts :: String -> (Expr Int -> Expr Int -> Expr Bool) -> Untyped -> Untyped -> Either String Some
compareInts _ con a b = do
  a' <- expect TInt a
  b' <- expect TInt b
  Right (Some TBool (con a' b'))

-- | A result whose type was only known at run time.
data Value = VInt Int | VBool Bool | VPair Value Value
  deriving (Show, Eq)

toValue :: Ty a -> a -> Value
toValue TInt n = VInt n
toValue TBool b = VBool b
toValue (TPair ta tb) (a, b) = VPair (toValue ta a) (toValue tb b)

-- | Check, evaluate, report.
run :: Untyped -> Either String Value
run u = do
  Some t e <- check u
  Right (toValue t (eval e))
