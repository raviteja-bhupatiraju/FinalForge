-- | Hindley-Milner type inference: the algorithm behind the types Haskell (and ML, OCaml, Rust
-- for locals...) works out so you do not write them.
--
-- The idea in four lines:
--
--   1. give every unknown a fresh type VARIABLE (@t0@, @t1@, ...);
--   2. walk the expression; every use puts a requirement on those variables
--      (a function applied to an @Int@ must accept an @Int@);
--   3. /unify/ solves each requirement: make two types equal by binding variables;
--   4. at a @let@, variables that nothing else depends on become @forall@ (polymorphism).
module Infer
  ( typeOf
  , TypeError (..)
  , showError
  , primitives
  ) where

import qualified Data.Map as Map
import Syntax

data TypeError
  = Mismatch Type Type
  | InfiniteType String Type
  | Unbound String
  deriving (Show, Eq)

showError :: TypeError -> String
showError (Mismatch a b) = "cannot make " ++ prettyType (normalize a) ++ " equal to " ++ prettyType (normalize b)
showError (InfiniteType v t) = "infinite type: " ++ v ++ " would have to contain itself in " ++ prettyType t
showError (Unbound x) = "unknown name " ++ x

type Subst = Map.Map String Type

-- | The state of inference: the next fresh variable number, and what we have learnt so far.
data St = St {counter :: Int, subst :: Subst}

-- | A tiny State-plus-Either monad, written out (see "Pure State" for how this works).
newtype Infer a = Infer {runInfer :: St -> Either TypeError (a, St)}

instance Functor Infer where
  fmap f (Infer g) = Infer $ \st -> fmap (\(a, st') -> (f a, st')) (g st)

instance Applicative Infer where
  pure a = Infer $ \st -> Right (a, st)
  Infer f <*> Infer g = Infer $ \st -> do
    (h, st1) <- f st
    (a, st2) <- g st1
    Right (h a, st2)

instance Monad Infer where
  Infer g >>= f = Infer $ \st -> do
    (a, st1) <- g st
    runInfer (f a) st1

throwT :: TypeError -> Infer a
throwT e = Infer (const (Left e))

fresh :: Infer Type
fresh = Infer $ \st -> Right (TVar ("t" ++ show (counter st)), st {counter = counter st + 1})

-- | Apply what we have learnt.  Bindings may mention other bound variables, so keep going.
applyS :: Subst -> Type -> Type
applyS s t@(TVar v) = maybe t (applyS s) (Map.lookup v s)
applyS s (TFun a b) = TFun (applyS s a) (applyS s b)
applyS _ t = t

zonk :: Type -> Infer Type
zonk t = Infer $ \st -> Right (applyS (subst st) t, st)

bind :: String -> Type -> Infer ()
bind v t
  | v `elem` freeVars t = throwT (InfiniteType v t) -- the occurs check: stops \x -> x x
  | otherwise = Infer $ \st -> Right ((), st {subst = Map.insert v t (subst st)})

-- | Make two types equal, or fail.
unify :: Type -> Type -> Infer ()
unify a b = do
  a' <- zonk a
  b' <- zonk b
  go a' b'
  where
    go TInt TInt = pure ()
    go TBool TBool = pure ()
    go (TVar x) (TVar y) | x == y = pure ()
    go (TVar x) t = bind x t
    go t (TVar x) = bind x t
    go (TFun a1 b1) (TFun a2 b2) = unify a1 a2 >> unify b1 b2
    go x y = throwT (Mismatch x y)

type Env = Map.Map String Scheme

-- | Replace the quantified variables by fresh ones: every use of a polymorphic name gets its own copy.
instantiate :: Scheme -> Infer Type
instantiate (Forall vs t) = do
  fs <- mapM (const fresh) vs
  let table = Map.fromList (zip vs fs)
      go (TVar v) = Map.findWithDefault (TVar v) v table
      go (TFun a b) = TFun (go a) (go b)
      go other = other
  pure (go t)

-- | Quantify the variables of @t@ that the environment does not mention.
generalize :: Env -> Type -> Infer Scheme
generalize env t = do
  envVars <- concat <$> mapM schemeVars (Map.elems env)
  t' <- zonk t
  pure (Forall [v | v <- freeVars t', v `notElem` envVars] t')
  where
    schemeVars (Forall bound ty) = do
      ty' <- zonk ty
      pure [v | v <- freeVars ty', v `notElem` bound]

infer :: Env -> Expr -> Infer Type
infer _ (EInt _) = pure TInt
infer _ (EBool _) = pure TBool
infer env (EVar x) = maybe (throwT (Unbound x)) instantiate (Map.lookup x env)
infer env (ELam x body) = do
  a <- fresh
  r <- infer (Map.insert x (Forall [] a) env) body -- a lambda's parameter is NOT polymorphic
  pure (TFun a r)
infer env (EApp f x) = do
  tf <- infer env f
  tx <- infer env x
  r <- fresh
  unify tf (TFun tx r)
  pure r
infer env (EIf c t e) = do
  tc <- infer env c
  unify tc TBool
  tt <- infer env t
  te <- infer env e
  unify tt te
  pure tt
infer env (ELet x rhs body) = do
  t <- infer env rhs
  scheme <- generalize env t -- a let-bound name IS polymorphic
  infer (Map.insert x scheme env) body

-- | The built-in names.
primitives :: Env
primitives =
  Map.fromList
    [ ("+", Forall [] (TFun TInt (TFun TInt TInt)))
    , ("-", Forall [] (TFun TInt (TFun TInt TInt)))
    , ("*", Forall [] (TFun TInt (TFun TInt TInt)))
    , ("==", Forall [] (TFun TInt (TFun TInt TBool)))
    , ("not", Forall [] (TFun TBool TBool))
    , ("fix", Forall ["a"] (TFun (TFun (TVar "a") (TVar "a")) (TVar "a"))) -- recursion: fix f = f (fix f)
    ]

-- | The type of an expression, with variables renamed to a, b, c...
typeOf :: Expr -> Either TypeError Type
typeOf e = do
  (t, st) <- runInfer (infer primitives e) (St 0 Map.empty)
  Right (normalize (applyS (subst st) t))
