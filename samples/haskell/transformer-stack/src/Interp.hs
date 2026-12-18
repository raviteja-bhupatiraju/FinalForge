{-# LANGUAGE ConstraintKinds #-}
{-# LANGUAGE FlexibleContexts #-}

-- | One interpreter, four effects, three ways to stack them.
--
-- Each effect is a /capability/ that a function asks for in its type:
--
--   * 'MonadReader' 'Config': read-only settings (step limit, tracing);
--   * 'MonadState'  'Store':  variables and a step counter that change;
--   * 'MonadError'  'EvalError': stop with an error;
--   * 'MonadWriter' [String]: append to the output.
--
-- 'eval' and 'exec' say "give me any monad with these four capabilities".  The runners at
-- the bottom choose a concrete stack, and the ORDER of the layers decides what you keep when
-- an error happens.  That is the one thing about monad transformers worth truly understanding.
module Interp
  ( Expr (..)
  , Op (..)
  , Stmt (..)
  , Config (..)
  , EvalError (..)
  , Store (..)
  , defaultConfig
  , emptyStore
  , exec
  , runKeepLog
  , runKeepAll
  , runKeepNothing
  , countdown
  , broken
  , forever
  ) where

import Control.Monad (when)
import Control.Monad.Except (ExceptT, MonadError, runExceptT, throwError)
import Control.Monad.Reader (MonadReader, ReaderT, asks, runReaderT)
import Control.Monad.State (MonadState, StateT, gets, modify, runStateT)
import Control.Monad.Writer (MonadWriter, Writer, WriterT, runWriter, runWriterT, tell)
import qualified Data.Map as M

data Op = Plus | Minus | Times | Divide | Less
  deriving (Show, Eq)

data Expr
  = Lit Int
  | Var String
  | Bin Op Expr Expr
  deriving (Show, Eq)

data Stmt
  = Assign String Expr
  | Print Expr
  | While Expr [Stmt] -- ^ loops while the condition is not 0
  | If Expr [Stmt] [Stmt]
  deriving (Show, Eq)

-- | Read-only settings.
data Config = Config {stepLimit :: Int, tracing :: Bool}
  deriving (Show)

-- | The things that can go wrong.
data EvalError = Unbound String | DivideByZero | StepLimit Int
  deriving (Show, Eq)

-- | The state: variables and how many statements have run.
data Store = Store {vars :: M.Map String Int, steps :: Int}
  deriving (Show, Eq)

defaultConfig :: Config
defaultConfig = Config {stepLimit = 1000, tracing = False}

emptyStore :: Store
emptyStore = Store M.empty 0

-- | All four capabilities together (a constraint synonym).
type MonadEval m = (MonadReader Config m, MonadState Store m, MonadError EvalError m, MonadWriter [String] m)

-- | Count a step; stop when the limit from the 'Config' is reached.
tick :: MonadEval m => m ()
tick = do
  limit <- asks stepLimit
  n <- gets steps
  when (n >= limit) (throwError (StepLimit limit))
  modify (\s -> s {steps = n + 1})

-- | Only logs when the Config says so.
trace :: MonadEval m => String -> m ()
trace msg = do
  on <- asks tracing
  when on (tell ["  trace: " ++ msg])

eval :: MonadEval m => Expr -> m Int
eval (Lit n) = pure n
eval (Var v) = gets (M.lookup v . vars) >>= maybe (throwError (Unbound v)) pure
eval (Bin op a b) = do
  x <- eval a
  y <- eval b
  case op of
    Plus -> pure (x + y)
    Minus -> pure (x - y)
    Times -> pure (x * y)
    Less -> pure (fromEnum (x < y))
    Divide
      | y == 0 -> throwError DivideByZero
      | otherwise -> pure (x `div` y)

exec :: MonadEval m => Stmt -> m ()
exec stmt = tick >> case stmt of
  Assign v e -> do
    x <- eval e
    modify (\s -> s {vars = M.insert v x (vars s)})
    trace (v ++ " := " ++ show x)
  Print e -> do
    x <- eval e
    tell ["print " ++ show x]
  While c body -> do
    ok <- eval c
    when (ok /= 0) (mapM_ exec body >> exec (While c body))
  If c yes no -> do
    ok <- eval c
    mapM_ exec (if ok /= 0 then yes else no)

-- Three stacks.  Read each type from the OUTSIDE in: the outermost layer is run first.

-- | Writer at the bottom: whatever was logged stays, but on an error the state is gone
-- (the answer is @Left error@, with no 'Store').
type KeepLog = ReaderT Config (StateT Store (ExceptT EvalError (Writer [String])))

runKeepLog :: Config -> [Stmt] -> (Either EvalError ((), Store), [String])
runKeepLog cfg prog = runWriter (runExceptT (runStateT (runReaderT (mapM_ exec prog :: KeepLog ()) cfg) emptyStore))

-- | Except above State above Writer: an error ends the program, but the state and the log
-- up to that moment both survive.  Usually what you want from an interpreter.
type KeepAll = ReaderT Config (ExceptT EvalError (StateT Store (Writer [String])))

runKeepAll :: Config -> [Stmt] -> ((Either EvalError (), Store), [String])
runKeepAll cfg prog = runWriter (runStateT (runExceptT (runReaderT (mapM_ exec prog :: KeepAll ()) cfg)) emptyStore)

-- | Everything on top of 'Either': one error and all is lost, even the log.
type KeepNothing = ReaderT Config (StateT Store (WriterT [String] (Either EvalError)))

runKeepNothing :: Config -> [Stmt] -> Either EvalError (((), Store), [String])
runKeepNothing cfg prog = runWriterT (runStateT (runReaderT (mapM_ exec prog :: KeepNothing ()) cfg) emptyStore)

-- Programs to try.

-- | Sums 5 + 4 + 3 + 2 + 1.
countdown :: [Stmt]
countdown =
  [ Assign "n" (Lit 5)
  , Assign "total" (Lit 0)
  , While
      (Bin Less (Lit 0) (Var "n"))
      [Assign "total" (Bin Plus (Var "total") (Var "n")), Assign "n" (Bin Minus (Var "n") (Lit 1))]
  , Print (Var "total")
  ]

-- | Prints once, then divides by zero.
broken :: [Stmt]
broken =
  [ Assign "crates" (Lit 12)
  , Print (Var "crates")
  , Assign "per_shelf" (Bin Divide (Var "crates") (Bin Minus (Lit 3) (Lit 3)))
  , Print (Lit 999)
  ]

-- | Never ends: stopped by the step limit.
forever :: [Stmt]
forever = [While (Lit 1) [Assign "x" (Lit 1)]]
