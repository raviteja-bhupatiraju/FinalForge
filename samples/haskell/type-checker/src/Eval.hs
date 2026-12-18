-- | Running the programs that passed the checker.  "Well-typed programs do not go wrong": there is
-- no case below for adding a Bool, because the type checker has already ruled it out.
module Eval (Value (..), eval, showValue) where

import qualified Data.Map as Map
import Syntax

data Value
  = VInt Int
  | VBool Bool
  | VClosure String Expr Env
  | VPrim String [Value] -- ^ a built-in, with the arguments it has so far
  | VFix Value

type Env = Map.Map String Value

showValue :: Value -> String
showValue (VInt n) = show n
showValue (VBool b) = if b then "true" else "false"
showValue _ = "<function>"

initial :: Env
initial = Map.fromList [(n, VPrim n []) | n <- ["+", "-", "*", "==", "not", "fix"]]

eval :: Expr -> Value
eval = evalIn initial

-- | Evaluate in an environment (call by value, closures capture their environment).
evalIn :: Env -> Expr -> Value
evalIn env expr = case expr of
  EInt n -> VInt n
  EBool b -> VBool b
  EVar x -> Map.findWithDefault (error ("unbound " ++ x)) x env
  ELam x b -> VClosure x b env
  EApp f a -> apply (evalIn env f) (evalIn env a)
  EIf c t e -> case evalIn env c of
    VBool True -> evalIn env t
    _ -> evalIn env e
  ELet x rhs b -> evalIn (Map.insert x (evalIn env rhs) env) b

apply :: Value -> Value -> Value
apply (VClosure x body env) arg = evalIn (Map.insert x arg env) body
apply (VPrim name args) arg = prim name (args ++ [arg])
apply (VFix f) arg = apply (apply f (VFix f)) arg
apply _ _ = error "not a function"

prim :: String -> [Value] -> Value
prim "+" [VInt a, VInt b] = VInt (a + b)
prim "-" [VInt a, VInt b] = VInt (a - b)
prim "*" [VInt a, VInt b] = VInt (a * b)
prim "==" [VInt a, VInt b] = VBool (a == b)
prim "not" [VBool b] = VBool (not b)
prim "fix" [f] = VFix f
prim name args = VPrim name args -- not enough arguments yet
