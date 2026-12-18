-- | The language and its types.
--
-- > \x -> x                              a function
-- > let double = \n -> n + n in double 4 a local definition
-- > if b then 1 else 2                   a conditional
-- > f x y                                application (left associative)
module Syntax
  ( Expr (..)
  , Type (..)
  , Scheme (..)
  , prettyType
  , normalize
  , freeVars
  ) where

import Data.List (nub)
import qualified Data.Map as Map

data Expr
  = EVar String
  | EInt Int
  | EBool Bool
  | ELam String Expr
  | EApp Expr Expr
  | ELet String Expr Expr
  | EIf Expr Expr Expr
  deriving (Show, Eq)

data Type
  = TInt
  | TBool
  | TVar String
  | TFun Type Type
  deriving (Show, Eq)

-- | A type with some variables bound by "for all": @forall a. a -> a@ is the type of the
-- identity function, usable at every type.  Types WITHOUT forall (a lambda's argument) are
-- fixed once chosen.  That difference is "let-polymorphism".
data Scheme = Forall [String] Type
  deriving (Show)

-- | @Int -> (Bool -> a)@ prints as @Int -> Bool -> a@, and @(Int -> Bool) -> a@ keeps its brackets.
prettyType :: Type -> String
prettyType = go False
  where
    go _ TInt = "Int"
    go _ TBool = "Bool"
    go _ (TVar v) = v
    go parens (TFun a b) = (if parens then \s -> "(" ++ s ++ ")" else id) (go True a ++ " -> " ++ go False b)

-- | The type variables of a type, in order of first appearance.
freeVars :: Type -> [String]
freeVars = nub . go
  where
    go (TVar v) = [v]
    go (TFun a b) = go a ++ go b
    go _ = []

-- | Rename variables to a, b, c, ... so that equal-shaped types look equal.
normalize :: Type -> Type
normalize t = rename t
  where
    names = [[c] | c <- ['a' .. 'z']] ++ [c : show n | n <- [1 :: Int ..], c <- ['a' .. 'z']]
    table = Map.fromList (zip (freeVars t) names)
    rename (TVar v) = TVar (Map.findWithDefault v v table)
    rename (TFun a b) = TFun (rename a) (rename b)
    rename other = other
