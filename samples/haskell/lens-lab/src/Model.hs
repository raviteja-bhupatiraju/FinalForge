-- | Harbor Foods' organization, as nested records.  The lenses are written out by hand
-- here so you can see there is no magic; with Template Haskell, @makeLenses ''Depot@ writes
-- exactly these.
module Model
  ( Person (..)
  , Depot (..)
  , Company (..)
  , name
  , age
  , city
  , manager
  , stock
  , companyName
  , depots
  , harborFoods
  ) where

import qualified Data.Map as Map
import Lens

data Person = Person {_name :: String, _age :: Int}
  deriving (Show, Eq)

data Depot = Depot {_city :: String, _manager :: Person, _stock :: Map.Map String Int}
  deriving (Show, Eq)

data Company = Company {_companyName :: String, _depots :: [Depot]}
  deriving (Show, Eq)

name :: Lens Person String
name = lens _name (\p v -> p {_name = v})

age :: Lens Person Int
age = lens _age (\p v -> p {_age = v})

city :: Lens Depot String
city = lens _city (\d v -> d {_city = v})

manager :: Lens Depot Person
manager = lens _manager (\d v -> d {_manager = v})

stock :: Lens Depot (Map.Map String Int)
stock = lens _stock (\d v -> d {_stock = v})

companyName :: Lens Company String
companyName = lens _companyName (\c v -> c {_companyName = v})

depots :: Lens Company [Depot]
depots = lens _depots (\c v -> c {_depots = v})

harborFoods :: Company
harborFoods =
  Company
    "Harbor Foods"
    [ Depot "Bayside" (Person "Maren Ode" 41) (Map.fromList [("trout", 40), ("rye", 120)])
    , Depot "Northpier" (Person "Teo Larsen" 35) (Map.fromList [("shrimp", 15), ("rye", 60)])
    , Depot "Southquay" (Person "Ines Varga" 52) (Map.fromList [("trout", 8)])
    ]
