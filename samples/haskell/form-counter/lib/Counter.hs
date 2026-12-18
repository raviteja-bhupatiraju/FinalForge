-- | The pure core of the counter: model, messages, update and view.
module Counter
  ( Model (..)
  , Msg (..)
  , View (..)
  , initial
  , update
  , view
  ) where

-- | Everything the program remembers.  The history makes Undo a pure operation:
-- the previous models are just values.
data Model = Model
  { count :: Int
  , step :: Int
  , history :: [Int]
  -- ^ earlier counts, newest first
  }
  deriving (Eq, Show)

-- | What can happen.
data Msg
  = Increment
  | Decrement
  | Reset
  | Undo
  deriving (Eq, Show)

initial :: Model
initial = Model {count = 0, step = 1, history = []}

-- | The only place the model changes.
update :: Msg -> Model -> Model
update Increment m = change (count m + step m) m
update Decrement m = change (count m - step m) m
update Reset m
  | count m == 0 = m
  | otherwise = change 0 m
update Undo m = case history m of
  [] -> m
  (previous : older) -> m {count = previous, history = older}

-- | A new count; the old one goes on the history (twenty are kept).
change :: Int -> Model -> Model
change n m = m {count = n, history = take 20 (count m : history m)}

-- | What the screen shows, as data.
data View = View
  { viewCount :: String
  , viewHistory :: String
  , viewCanUndo :: Bool
  }
  deriving (Eq, Show)

view :: Model -> View
view m =
  View
    { viewCount = show (count m)
    , viewHistory = case history m of
        [] -> "No changes yet"
        hs -> "Before: " ++ unwords (map show (take 8 hs))
    , viewCanUndo = not (null (history m))
    }
