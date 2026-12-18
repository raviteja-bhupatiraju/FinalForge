-- | The pure core of the to-do list: model, messages, update and view.
module Todo
  ( Item (..)
  , Model (..)
  , Msg (..)
  , View (..)
  , initial
  , update
  , view
  ) where

import Data.Char (isSpace)

data Item = Item
  { itemId :: Int
  , itemText :: String
  , itemDone :: Bool
  }
  deriving (Eq, Show)

data Model = Model
  { items :: [Item]
  , draft :: String
  -- ^ the text in the entry field
  , nextId :: Int
  }
  deriving (Eq, Show)

-- | What can happen.  Rows are positions in the list as shown.
data Msg
  = DraftChanged String
  | Add
  | Toggle Int
  | Remove Int
  | ClearDone
  deriving (Eq, Show)

initial :: Model
initial = Model {items = [], draft = "", nextId = 1}

-- | The only place the model changes.
update :: Msg -> Model -> Model
update (DraftChanged t) m = m {draft = t}
update Add m
  | all isSpace (draft m) = m
  | otherwise =
      m
        { items = items m ++ [Item (nextId m) (trim (draft m)) False]
        , draft = ""
        , nextId = nextId m + 1
        }
update (Toggle i) m = m {items = modifyAt i (\x -> x {itemDone = not (itemDone x)}) (items m)}
update (Remove i) m = m {items = removeAt i (items m)}
update ClearDone m = m {items = filter (not . itemDone) (items m)}

trim :: String -> String
trim = f . f where f = reverse . dropWhile isSpace

modifyAt :: Int -> (a -> a) -> [a] -> [a]
modifyAt i f xs = [if k == i then f x else x | (k, x) <- zip [0 ..] xs]

removeAt :: Int -> [a] -> [a]
removeAt i xs = [x | (k, x) <- zip [0 ..] xs, k /= i]

-- | What the screen shows, as data.
data View = View
  { viewLines :: [String]
  , viewDraft :: String
  , viewStatus :: String
  , viewCanAdd :: Bool
  , viewCanClear :: Bool
  }
  deriving (Eq, Show)

view :: Model -> View
view m =
  View
    { viewLines = map line (items m)
    , viewDraft = draft m
    , viewStatus = status
    , viewCanAdd = not (all isSpace (draft m))
    , viewCanClear = done > 0
    }
  where
    line i = (if itemDone i then "[x] " else "[ ] ") ++ itemText i
    total = length (items m)
    done = length (filter itemDone (items m))
    status
      | total == 0 = "Nothing to do"
      | otherwise = show done ++ " of " ++ show total ++ " done"
