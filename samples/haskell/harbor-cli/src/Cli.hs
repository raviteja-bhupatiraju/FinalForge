-- | The command line, described as DATA.
--
-- optparse-applicative builds a parser from small pieces with @<$>@ and @<*>@.  Because 'Parser'
-- is an 'Applicative', the shape of the options mirrors the shape of the result:
--
-- > Price <$> argument ...  <*> option ... <*> option ...
--
-- builds a @Price sku qty discount@ value.  From the same description the library generates
-- parsing, validation, error messages and @--help@.
module Cli
  ( Command (..)
  , commandParser
  , parserInfo
  , run
  , parseArgs
  ) where

import Catalog
import Data.Char (toLower)
import Options.Applicative

-- | What the user asked for.  The tool's logic works on this, never on strings.
data Command
  = List (Maybe Category) SortBy
  | Price String Int Int
  | Categories
  deriving (Show, Eq)

category' :: ReadM Category
category' = maybeReader $ \s -> lookup (map toLower s) [(map toLower (show c), c) | c <- [minBound .. maxBound]]

sortBy' :: ReadM SortBy
sortBy' = maybeReader $ \s -> case map toLower s of
  "name" -> Just ByName
  "price" -> Just ByPrice
  _ -> Nothing

listCommand :: Parser Command
listCommand =
  List
    <$> optional (option category' (long "category" <> short 'c' <> metavar "CATEGORY" <> help "Only fish, bread or soup"))
    <*> option sortBy' (long "sort" <> short 's' <> metavar "name|price" <> value ByName <> showDefaultWith (const "name") <> help "Sort order")

priceCommand :: Parser Command
priceCommand =
  Price
    <$> strArgument (metavar "SKU" <> help "Product code, e.g. TR-01")
    <*> option positive (long "qty" <> short 'n' <> metavar "N" <> value 1 <> showDefault <> help "How many")
    <*> option percent (long "discount" <> short 'd' <> metavar "PERCENT" <> value 0 <> showDefault <> help "Discount from 0 to 100")
  where
    positive = auto >>= \n -> if n >= 1 then pure n else readerError "must be at least 1"
    percent = auto >>= \n -> if n >= 0 && n <= 100 then pure n else readerError "must be between 0 and 100"

-- | Subcommands: @list@, @price@, @categories@.  With no subcommand at all, @list@.
commandParser :: Parser Command
commandParser =
  hsubparser
    ( command "list" (info listCommand (progDesc "List products"))
        <> command "price" (info priceCommand (progDesc "Price an order line"))
        <> command "categories" (info (pure Categories) (progDesc "Show the product categories"))
    )
    <|> pure (List Nothing ByName)

parserInfo :: ParserInfo Command
parserInfo =
  info
    (commandParser <**> helper)
    (fullDesc <> progDesc "Look up Harbor Foods products and prices" <> header "harbor-cli - a small catalog tool")

-- | Run the parser on a list of arguments WITHOUT touching the real command line or exiting.
-- A pure function, so tests (and you in GHCi) can call it.
parseArgs :: [String] -> Either String Command
parseArgs args = case execParserPure defaultPrefs parserInfo args of
  Success c -> Right c
  Failure f -> Left (fst (renderFailure f "harbor-cli"))
  CompletionInvoked _ -> Left "completion"

-- | Do what the command says; the result is the lines to print.
run :: Command -> [String]
run (List cat order) = [sku p ++ "  " ++ pad (title p) ++ formatCents (cents p) | p <- listProducts cat order]
  where
    width = maximum (map (length . title) catalog) + 2
    pad s = s ++ replicate (width - length s) ' '
run (Price code qty discount) = case priceFor code qty discount of
  Nothing -> ["unknown product " ++ code]
  Just c -> [show qty ++ " x " ++ code ++ " at " ++ show discount ++ "% off: " ++ formatCents c]
run Categories = map show [minBound .. maxBound :: Category]
