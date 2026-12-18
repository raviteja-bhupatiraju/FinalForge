{-# LANGUAGE FlexibleInstances #-}
{-# LANGUAGE ForeignFunctionInterface #-}
{-# LANGUAGE MultiParamTypeClasses #-}
{-# LANGUAGE ScopedTypeVariables #-}

-- | CCL for Haskell: the C ABI of CCL (@ccl.h@, @libccl.a@, linked
-- statically) over the foreign function interface, with nothing but @base@.
--
-- The typed classes are in @Ccl.<Class>@ (@Ccl.Button@, @Ccl.Label@, ...),
-- generated from CCL's reflection by @ccl-bindgen classes haskell@: a
-- @newtype@ over 'Component', a getter and a setter per property, a function
-- per method, @onX@ per event.  Use them qualified:
--
-- > import qualified Ccl.Label as Label
-- > Label.setCaption label "Hello"
--
-- Forms come from @.rfm@ files designed in Final Forge ('loadForm'); the IDE
-- writes the code that finds the components and wires the handlers.
--
-- __Threads.__  CCL belongs to the thread that made the app, and that must be
-- the OS thread that runs the message loop.  GHC runs @main@ in a /bound/
-- thread (on the process's main OS thread, with or without @-threaded@), so
-- call 'newApp' and 'run' from @main@ and not from 'Control.Concurrent.forkIO'.
-- Every call that can run a handler is a /safe/ foreign call, so handlers
-- (callbacks into Haskell) work.  With the non-threaded runtime the whole
-- program is stuck inside 'run' (other Haskell threads do not run); with
-- @-threaded@ they do, and they reach the user interface with 'post'.
-- An exception that escapes a handler is reported on stderr and never unwinds
-- into Rust; 'System.Exit.exitWith' inside a handler ends 'run' and is
-- rethrown by it.
module Ccl
  ( -- * Errors
    CclError (..)
  , check
    -- * The application
  , App (..)
  , AppRaw
  , newApp
  , newAppWith
  , freeApp
  , withApp
  , run
  , terminate
  , processMessages
  , pump
  , sync
  , setMaterialDark
  , registerAll
  , registerClass
  , loadForm
  , showForm
  , hideForm
  , showModal
  , showMessage
    -- * Components and properties
  , Component (..)
  , IsComponent (..)
  , noComponent
  , isNoComponent
  , find
  , findMaybe
  , formOf
  , componentName
  , componentClass
  , click
  , propList
  , methodList
  , getStr
  , setStr
  , getInt
  , setInt
  , getBool
  , setBool
  , getFloat
  , setFloat
    -- * Enumerations
  , CclIdent (..)
  , identName
  , identFrom
  , getIdent
  , setIdent
    -- * Values and methods
  , Rect (..)
  , Point (..)
  , Value (..)
  , callMethod
  , asBool
  , asInt
  , asFloat
  , asStr
  , asColor
  , asList
  , asRect
  , asPoint
  , asComponent
    -- * Events
  , Event (..)
  , HasEvent (..)
  , FromEvent (..)
  , Handler
  , Handles (..)
  , bindEvent
  , registerMethod
  , argsType
  , getField
  , setField
  , canvasCall
    -- * Other threads
  , Sender
  , newSender
  , post
  , runBackground
    -- * Strings
  , withUtf8
  , peekUtf8
  ) where

import Control.Concurrent (ThreadId, forkIO, isCurrentThreadBound)
import Control.Exception (Exception, SomeException, bracket, catch, fromException, throwIO, try)
import Control.Monad (void, when)
import Data.IORef (IORef, newIORef, readIORef, writeIORef)
import Data.Int (Int32, Int64)
import Data.List (elemIndex, intercalate)
import Data.Word (Word32, Word64)
import Foreign.C.String (CString)
import Foreign.C.Types (CBool (..), CInt (..))
import Foreign.Marshal.Alloc (alloca, allocaBytes)
import Foreign.Marshal.Utils (fillBytes, fromBool)
import Foreign.Ptr (FunPtr, Ptr, nullPtr, plusPtr)
import Foreign.Storable (peek, peekByteOff, pokeByteOff)
import Foreign.StablePtr (castPtrToStablePtr, castStablePtrToPtr, deRefStablePtr, freeStablePtr, newStablePtr)
import qualified GHC.Foreign as GF
import GHC.IO.Encoding (utf8)
import System.Exit (ExitCode)
import System.IO (hPutStrLn, stderr)
import System.IO.Unsafe (unsafePerformIO)

-- ---------------------------------------------------------------------------
-- The C ABI
-- ---------------------------------------------------------------------------

data AppRaw
data ArgsRaw
data SenderRaw

type CclId = Word64

type RawEventFn = Ptr AppRaw -> CclId -> Ptr ArgsRaw -> Ptr () -> IO ()
type RawFreeFn = Ptr () -> IO ()
type RawJobFn = Ptr AppRaw -> Ptr () -> IO ()

foreign import ccall "wrapper" mkEventFn :: RawEventFn -> IO (FunPtr RawEventFn)
foreign import ccall "wrapper" mkFreeFn :: RawFreeFn -> IO (FunPtr RawFreeFn)
foreign import ccall "wrapper" mkJobFn :: RawJobFn -> IO (FunPtr RawJobFn)

foreign import ccall "ccl_app_new" c_app_new :: Word32 -> CString -> IO (Ptr AppRaw)
foreign import ccall "ccl_app_free" c_app_free :: Ptr AppRaw -> IO CInt
foreign import ccall "ccl_last_error" c_last_error :: IO CString
foreign import ccall "ccl_material_dark" c_material_dark :: Ptr AppRaw -> CInt -> IO CInt
foreign import ccall "ccl_register_all" c_register_all :: Ptr AppRaw -> IO CInt
foreign import ccall "ccl_register_class" c_register_class :: Ptr AppRaw -> CString -> IO CInt
foreign import ccall "ccl_register_method" c_register_method :: Ptr AppRaw -> CString -> FunPtr RawEventFn -> Ptr () -> FunPtr RawFreeFn -> IO CInt
foreign import ccall "ccl_load_form" c_load_form :: Ptr AppRaw -> CString -> Ptr CclId -> IO CInt
foreign import ccall "ccl_find" c_find :: Ptr AppRaw -> CclId -> CString -> IO CclId
foreign import ccall "ccl_form_of" c_form_of :: Ptr AppRaw -> CclId -> IO CclId
foreign import ccall "ccl_component_name" c_component_name :: Ptr AppRaw -> CclId -> IO CString
foreign import ccall "ccl_component_class" c_component_class :: Ptr AppRaw -> CclId -> IO CString
foreign import ccall "ccl_get_str" c_get_str :: Ptr AppRaw -> CclId -> CString -> Ptr CString -> IO CInt
foreign import ccall "ccl_get_int" c_get_int :: Ptr AppRaw -> CclId -> CString -> Ptr Int64 -> IO CInt
foreign import ccall "ccl_get_bool" c_get_bool :: Ptr AppRaw -> CclId -> CString -> Ptr CBool -> IO CInt
foreign import ccall "ccl_set_str" c_set_str :: Ptr AppRaw -> CclId -> CString -> CString -> IO CInt
foreign import ccall "ccl_set_int" c_set_int :: Ptr AppRaw -> CclId -> CString -> Int64 -> IO CInt
foreign import ccall "ccl_set_bool" c_set_bool :: Ptr AppRaw -> CclId -> CString -> CBool -> IO CInt
foreign import ccall "ccl_prop_list" c_prop_list :: Ptr AppRaw -> CclId -> Ptr CString -> IO CInt
foreign import ccall "ccl_bind_event" c_bind_event :: Ptr AppRaw -> CclId -> CString -> FunPtr RawEventFn -> Ptr () -> FunPtr RawFreeFn -> IO CInt
foreign import ccall "ccl_args_type" c_args_type :: Ptr ArgsRaw -> IO CString
foreign import ccall "ccl_args_get" c_args_get :: Ptr ArgsRaw -> CString -> Ptr () -> IO CInt
foreign import ccall "ccl_args_set" c_args_set :: Ptr ArgsRaw -> CString -> Ptr () -> IO CInt
foreign import ccall "ccl_call" c_call :: Ptr AppRaw -> CclId -> CString -> Ptr () -> CInt -> Ptr () -> IO CInt
foreign import ccall "ccl_method_list" c_method_list :: Ptr AppRaw -> CclId -> Ptr CString -> IO CInt
foreign import ccall "ccl_canvas_call" c_canvas_call :: Ptr ArgsRaw -> CString -> Ptr () -> CInt -> Ptr () -> IO CInt
foreign import ccall "ccl_show_form" c_show_form :: Ptr AppRaw -> CclId -> IO CInt
foreign import ccall "ccl_hide_form" c_hide_form :: Ptr AppRaw -> CclId -> IO CInt
foreign import ccall "ccl_show_modal" c_show_modal :: Ptr AppRaw -> CclId -> IO CInt
foreign import ccall "ccl_run" c_run :: Ptr AppRaw -> IO CInt
foreign import ccall "ccl_terminate" c_terminate :: Ptr AppRaw -> IO CInt
foreign import ccall "ccl_process_messages" c_process_messages :: Ptr AppRaw -> IO CInt
foreign import ccall "ccl_sync" c_sync :: Ptr AppRaw -> IO CInt
foreign import ccall "ccl_pump" c_pump :: Ptr AppRaw -> Word32 -> IO CInt
foreign import ccall "ccl_click" c_click :: Ptr AppRaw -> CclId -> IO CInt
foreign import ccall "ccl_show_message" c_show_message :: Ptr AppRaw -> CString -> IO CInt
foreign import ccall "ccl_sender_new" c_sender_new :: Ptr AppRaw -> IO (Ptr SenderRaw)
foreign import ccall "ccl_sender_queue" c_sender_queue :: Ptr SenderRaw -> FunPtr RawJobFn -> Ptr () -> IO CInt

-- ---------------------------------------------------------------------------
-- Errors and strings
-- ---------------------------------------------------------------------------

-- | CCL refused: its status code (@CCL_E_*@, negative) and message.
data CclError = CclError {cclCode :: Int, cclMessage :: String}

instance Show CclError where
  show (CclError c m) = "CclError " ++ show c ++ ": " ++ m

instance Exception CclError

-- | Throws 'CclError' for a negative status.
check :: CInt -> IO ()
check code
  | code >= 0 = pure ()
  | otherwise = do
      p <- c_last_error
      msg <- if p == nullPtr then pure "" else peekUtf8 p
      throwIO (CclError (fromIntegral code) msg)

-- | A UTF-8, NUL-terminated copy of a string for the call.
withUtf8 :: String -> (CString -> IO a) -> IO a
withUtf8 = GF.withCString utf8

-- | Reads a UTF-8 C string (copying it: CCL's strings are valid until the next call).
peekUtf8 :: CString -> IO String
peekUtf8 = GF.peekCString utf8

-- ---------------------------------------------------------------------------
-- The application
-- ---------------------------------------------------------------------------

-- | The application.  Make it with 'withApp' (or 'newApp') in @main@.
newtype App = App {appPtr :: Ptr AppRaw}

-- | An app with the platform's widgetset (@CCL_WIDGETSET@ chooses another).
newApp :: IO App
newApp = newAppWith ""

-- | An app with a widgetset by name (@"gtk"@, @"win32"@, @"text"@, @"nogui"@; empty: the platform's).
newAppWith :: String -> IO App
newAppWith widgetset = do
  bound <- isCurrentThreadBound
  when (not bound) $
    throwIO (CclError (-7) "newApp must run in a bound thread: call it from main, not from forkIO (CCL belongs to the OS thread that runs its message loop)")
  p <- if null widgetset then c_app_new 0 nullPtr else withUtf8 widgetset (c_app_new 0)
  when (p == nullPtr) $ do
    e <- c_last_error
    msg <- if e == nullPtr then pure "ccl_app_new failed" else peekUtf8 e
    throwIO (CclError (-8) msg)
  pure (App p)

-- | Frees the app and everything in it.
freeApp :: App -> IO ()
freeApp (App p) = check =<< c_app_free p

-- | Makes an app, runs the action and frees the app.
withApp :: (App -> IO a) -> IO a
withApp = bracket newApp freeApp

-- | The Material look, dark or light (a runtime built for Skia; the Skia widgetset starts light).
setMaterialDark :: App -> Bool -> IO ()
setMaterialDark (App p) dark = check =<< c_material_dark p (if dark then 1 else 0)

-- | Registers every class (links them all: prefer the generated @register@ of the classes you use).
registerAll :: App -> IO ()
registerAll (App p) = check =<< c_register_all p

-- | Registers a class by its @.rfm@ name (links every class).
registerClass :: App -> String -> IO ()
registerClass (App p) n = withUtf8 n $ \s -> check =<< c_register_class p s

-- | Loads a form from the text of a @.rfm@ (hidden; the first form loaded is the main form).
loadForm :: App -> String -> IO Component
loadForm (App p) rfm = withUtf8 rfm $ \s -> alloca $ \out -> do
  check =<< c_load_form p s out
  Component p <$> peek out

showForm, hideForm, showModal :: Component -> IO ()
showForm (Component a i) = check =<< c_show_form a i
hideForm (Component a i) = check =<< c_hide_form a i
-- | Shows a form modally; returns when it closes.
showModal (Component a i) = check =<< c_show_modal a i

showMessage :: App -> String -> IO ()
showMessage (App p) m = withUtf8 m $ \s -> check =<< c_show_message p s

{-# NOINLINE pendingExit #-}
pendingExit :: IORef (Maybe ExitCode)
pendingExit = unsafePerformIO (newIORef Nothing)

-- | Shows the main form and runs the message loop until the app ends.
run :: App -> IO ()
run (App p) = do
  r <- c_run p
  pending <- readIORef pendingExit
  writeIORef pendingExit Nothing
  case pending of
    Just e -> throwIO e
    Nothing -> check r

-- | Ends 'run'.
terminate :: App -> IO ()
terminate (App p) = check =<< c_terminate p

-- | Handles the pending messages and returns (tests, long computations).
processMessages :: App -> IO ()
processMessages (App p) = check =<< c_process_messages p

-- | Handles messages @n@ times (tests).
pump :: App -> Int -> IO ()
pump (App p) n = check =<< c_pump p (fromIntegral n)

-- | Brings the screen up to date.
sync :: App -> IO ()
sync (App p) = check =<< c_sync p

-- ---------------------------------------------------------------------------
-- Components and properties
-- ---------------------------------------------------------------------------

-- | A component of a running app, by id (a stale id fails with 'CclError').
data Component = Component {compApp :: !(Ptr AppRaw), compId :: !CclId}
  deriving (Eq, Show)

-- | What the typed classes (@Ccl.Button.Button@...) are: a 'Component'.
class IsComponent a where
  toComponent :: a -> Component
  fromComponent :: Component -> a

instance IsComponent Component where
  toComponent = id
  fromComponent = id

noneId :: CclId
noneId = maxBound

-- | The "nothing" reference.
noComponent :: Ptr AppRaw -> Component
noComponent a = Component a noneId

isNoComponent :: Component -> Bool
isNoComponent c = compId c == noneId

-- | The component called @name@ of a form; fails when there is none.
find :: Component -> String -> IO Component
find owner n =
  findMaybe owner n >>= maybe (throwIO (CclError (-2) ("no component named " ++ n))) pure

findMaybe :: Component -> String -> IO (Maybe Component)
findMaybe (Component a i) n = withUtf8 n $ \s -> do
  r <- c_find a i s
  pure (if r == noneId then Nothing else Just (Component a r))

-- | The form a component belongs to (a form is its own).
formOf :: Component -> IO Component
formOf (Component a i) = Component a <$> c_form_of a i

componentName, componentClass :: Component -> IO String
componentName (Component a i) = c_component_name a i >>= text
componentClass (Component a i) = c_component_class a i >>= text

text :: CString -> IO String
text p
  | p == nullPtr = throwIO (CclError (-2) "no such component")
  | otherwise = peekUtf8 p

-- | Clicks a control as the user would.
click :: IsComponent c => c -> IO ()
click x = let Component a i = toComponent x in check =<< c_click a i

getStr :: Component -> String -> IO String
getStr (Component a i) path = withUtf8 path $ \pp -> alloca $ \out -> do
  check =<< c_get_str a i pp out
  peek out >>= peekUtf8

setStr :: Component -> String -> String -> IO ()
setStr (Component a i) path v = withUtf8 path $ \pp -> withUtf8 v $ \vp -> check =<< c_set_str a i pp vp

getInt :: Component -> String -> IO Int
getInt (Component a i) path = withUtf8 path $ \pp -> alloca $ \out -> do
  check =<< c_get_int a i pp out
  fromIntegral <$> peek out

setInt :: Component -> String -> Int -> IO ()
setInt (Component a i) path v = withUtf8 path $ \pp -> check =<< c_set_int a i pp (fromIntegral v)

getBool :: Component -> String -> IO Bool
getBool (Component a i) path = withUtf8 path $ \pp -> alloca $ \out -> do
  check =<< c_get_bool a i pp out
  (/= 0) <$> peek out

setBool :: Component -> String -> Bool -> IO ()
setBool (Component a i) path v = withUtf8 path $ \pp -> check =<< c_set_bool a i pp (fromBool v)

-- | Floats travel as text through the C ABI.
getFloat :: Component -> String -> IO Double
getFloat c path = do
  s <- getStr c path
  case reads s of
    [(d, "")] -> pure d
    _ -> throwIO (CclError (-4) (path ++ " is not a number: " ++ s))

setFloat :: Component -> String -> Double -> IO ()
setFloat c path v = setStr c path (show v)

-- | The published properties, one per line.
propList :: Component -> IO [String]
propList (Component a i) = alloca $ \out -> do
  check =<< c_prop_list a i out
  lines <$> (peek out >>= peekUtf8)

-- | @Name(param: Kind): Kind@ per method.
methodList :: Component -> IO [String]
methodList (Component a i) = alloca $ \out -> do
  check =<< c_method_list a i out
  lines <$> (peek out >>= peekUtf8)

-- ---------------------------------------------------------------------------
-- Enumerations (the identifiers of the @.rfm@: @alClient@, @bsSingle@)
-- ---------------------------------------------------------------------------

-- | An enumeration CCL transports as identifiers; the generated types
-- (@Ccl.Enums@) derive 'Enum' and 'Bounded' and list their names in order.
class (Enum a, Bounded a) => CclIdent a where
  -- | The identifiers in constructor order (ignores its argument).
  identNames :: a -> [String]

identName :: CclIdent a => a -> String
identName x = identNames x !! fromEnum x

-- | The value an identifier names (case does not matter).
identFrom :: forall a. CclIdent a => String -> Maybe a
identFrom s = fmap toEnum (elemIndex (lower s) (map lower (identNames (undefined :: a))))
  where
    lower = map (\c -> if c >= 'A' && c <= 'Z' then toEnum (fromEnum c + 32) else c)

getIdent :: forall a. CclIdent a => Component -> String -> IO a
getIdent c path = do
  s <- getStr c path
  maybe (throwIO (CclError (-4) (path ++ ": unknown identifier " ++ s))) pure (identFrom s)

setIdent :: CclIdent a => Component -> String -> a -> IO ()
setIdent c path = setStr c path . identName

-- ---------------------------------------------------------------------------
-- Values and methods
-- ---------------------------------------------------------------------------

data Rect = Rect {rectLeft, rectTop, rectRight, rectBottom :: !Int}
  deriving (Eq, Show)

data Point = Point {pointX, pointY :: !Int}
  deriving (Eq, Show)

-- | A method argument or result, an event argument field (@CclValue@).
data Value
  = VNil
  | VBool !Bool
  | VInt !Int
  | VFloat !Double
  | VStr String
  | -- | 0xRRGGBB
    VColor !Int
  | VRef !Component
  | -- | lines
    VList [String]
  | VRect !Rect
  | VPoint !Point
  deriving (Eq, Show)

valueSize :: Int
valueSize = 48

-- | The C string a value needs (strings and lists), alive during the action.
withValueText :: Value -> (CString -> IO a) -> IO a
withValueText (VStr s) f = withUtf8 s f
withValueText (VList ls) f = withUtf8 (intercalate "\n" ls) f
withValueText _ f = f nullPtr

pokeValue :: Ptr () -> CString -> Value -> IO ()
pokeValue p s v = do
  fillBytes p 0 valueSize
  let kind :: Int32 -> IO ()
      kind = pokeByteOff p 0
      putI :: Int64 -> IO ()
      putI = pokeByteOff p 8
  case v of
    VNil -> kind 0
    VBool b -> kind 1 >> (pokeByteOff p 4 (if b then 1 else 0 :: Int32))
    VInt n -> kind 2 >> putI (fromIntegral n)
    VFloat d -> kind 3 >> pokeByteOff p 16 d
    VStr _ -> kind 4 >> pokeByteOff p 24 s
    VColor n -> kind 5 >> putI (fromIntegral n)
    VRef c -> kind 6 >> putI (fromIntegral (compId c))
    VList _ -> kind 7 >> pokeByteOff p 24 s
    VRect (Rect l t r b) -> kind 8 >> mapM_ (\(o, x) -> pokeByteOff p (32 + 4 * o) (fromIntegral x :: Int32)) (zip [0 ..] [l, t, r, b])
    VPoint (Point x y) -> kind 9 >> mapM_ (\(o, n) -> pokeByteOff p (32 + 4 * o) (fromIntegral n :: Int32)) (zip [0 ..] [x, y])

peekValue :: Ptr AppRaw -> Ptr () -> IO Value
peekValue app p = do
  k <- peekByteOff p 0 :: IO Int32
  b <- peekByteOff p 4 :: IO Int32
  i <- peekByteOff p 8 :: IO Int64
  f <- peekByteOff p 16 :: IO Double
  s <- peekByteOff p 24 :: IO CString
  r <- mapM (\o -> fromIntegral <$> (peekByteOff p (32 + 4 * o) :: IO Int32)) [0 .. 3]
  let str = if s == nullPtr then pure "" else peekUtf8 s
  case k of
    1 -> pure (VBool (b /= 0))
    2 -> pure (VInt (fromIntegral i))
    3 -> pure (VFloat f)
    4 -> VStr <$> str
    5 -> pure (VColor (fromIntegral i))
    6 -> pure (VRef (Component app (fromIntegral i)))
    7 -> (\t -> VList (if null t then [] else splitLines t)) <$> str
    8 -> pure (VRect (Rect (r !! 0) (r !! 1) (r !! 2) (r !! 3)))
    9 -> pure (VPoint (Point (r !! 0) (r !! 1)))
    _ -> pure VNil

splitLines :: String -> [String]
splitLines t = case break (== '\n') t of
  (a, []) -> [a]
  (a, _ : rest) -> a : splitLines rest

-- | Marshals values into a C array for the call.
withValues :: [Value] -> (Ptr () -> CInt -> IO a) -> IO a
withValues vs act = allocaBytes (max 1 (valueSize * n)) $ \arr -> go arr 0 vs
  where
    n = length vs
    go arr _ [] = act arr (fromIntegral n)
    go arr i (v : rest) = withValueText v $ \s -> do
      pokeValue (arr `plusPtr` (valueSize * i)) s v
      go arr (i + 1) rest

-- | Calls method @name@ of a component by name (the generated modules wrap this with types).
callMethod :: Component -> String -> [Value] -> IO Value
callMethod (Component a i) name args = withUtf8 name $ \np -> withValues args $ \argv argc -> allocaBytes valueSize $ \out -> do
  fillBytes out 0 valueSize
  check =<< c_call a i np argv argc out
  peekValue a out

asBool :: Value -> Bool
asBool (VBool b) = b
asBool (VInt n) = n /= 0
asBool _ = False

asInt :: Value -> Int
asInt (VInt n) = n
asInt (VFloat d) = truncate d
asInt (VColor n) = n
asInt (VBool b) = fromEnum b
asInt _ = 0

asFloat :: Value -> Double
asFloat (VFloat d) = d
asFloat (VInt n) = fromIntegral n
asFloat _ = 0

asStr :: Value -> String
asStr (VStr s) = s
asStr _ = ""

asColor :: Value -> Int
asColor = asInt

asList :: Value -> [String]
asList (VList l) = l
asList _ = []

asRect :: Value -> Rect
asRect (VRect r) = r
asRect _ = Rect 0 0 0 0

asPoint :: Value -> Point
asPoint (VPoint p) = p
asPoint _ = Point 0 0

asComponent :: Value -> Maybe Component
asComponent (VRef c) | not (isNoComponent c) = Just c
asComponent _ = Nothing

-- ---------------------------------------------------------------------------
-- Events
-- ---------------------------------------------------------------------------

-- | The running event: its sender and its arguments (valid inside the handler).
data Event = Event {eventSender :: !Component, eventArgs :: !(Ptr ArgsRaw)}

-- | A handler.
type Handler = Event -> IO ()

-- | The typed arguments of an event (@Ccl.Args@: 'KeyArgs'...) are an 'Event'.
class HasEvent a where
  toEvent :: a -> Event

instance HasEvent Event where
  toEvent = id

class FromEvent a where
  fromEvent :: Event -> a

instance FromEvent Event where
  fromEvent = id

-- | @Mouse@, @Key@, @Paint@...: the name of the event's argument type (@()@ when it has none).
argsType :: Event -> IO String
argsType (Event _ a) = c_args_type a >>= peekUtf8

-- | A field of the event's arguments by name (@"x"@, @"can_close"@).
getField :: Event -> String -> IO Value
getField (Event s a) f = withUtf8 f $ \fp -> allocaBytes valueSize $ \out -> do
  fillBytes out 0 valueSize
  check =<< c_args_get a fp out
  peekValue (compApp s) out

setField :: Event -> String -> Value -> IO ()
setField (Event _ a) f v = withUtf8 f $ \fp -> withValueText v $ \s -> allocaBytes valueSize $ \p -> do
  pokeValue p s v
  check =<< c_args_set a fp p

-- | A call on the canvas of a paint-time event (@FillRect@, @TextOut@...).
canvasCall :: Event -> String -> [Value] -> IO Value
canvasCall (Event s a) name args = withUtf8 name $ \np -> withValues args $ \argv argc -> allocaBytes valueSize $ \out -> do
  fillBytes out 0 valueSize
  check =<< c_canvas_call a np argv argc out
  peekValue (compApp s) out

-- Callbacks.  One C function for all handlers; @user@ is a 'StablePtr' to the
-- Haskell handler, freed by CCL's @free_user@ (the second C function).

{-# NOINLINE trampolinePtr #-}
trampolinePtr :: FunPtr RawEventFn
trampolinePtr = unsafePerformIO (mkEventFn trampoline)

{-# NOINLINE freePtr #-}
freePtr :: FunPtr RawFreeFn
freePtr = unsafePerformIO (mkFreeFn (\u -> freeStablePtr (castPtrToStablePtr u)))

trampoline :: RawEventFn
trampoline app sender args user = do
  h <- deRefStablePtr (castPtrToStablePtr user) :: IO Handler
  h (Event (Component app sender) args) `catch` \(e :: SomeException) ->
    case fromException e of
      Just (code :: ExitCode) -> do
        writeIORef pendingExit (Just code)
        void (c_terminate app)
      Nothing -> hPutStrLn stderr ("ccl: unhandled exception in an event handler: " ++ show e)

-- | Binds a handler to an event of a component (@"OnClick"@).
bindEvent :: Component -> String -> Handler -> IO ()
bindEvent (Component a i) event h = withUtf8 event $ \ep -> do
  sp <- newStablePtr h
  r <- c_bind_event a i ep trampolinePtr (castStablePtrToPtr sp) freePtr
  when (r < 0) (freeStablePtr sp)
  check r

-- | A method the @.rfm@ names (@OnClick = Button1Click@), registered before the form loads.
registerMethod :: App -> String -> Handler -> IO ()
registerMethod (App a) name h = withUtf8 name $ \np -> do
  sp <- newStablePtr h
  r <- c_register_method a np trampolinePtr (castStablePtrToPtr sp) freePtr
  when (r < 0) (freeStablePtr sp)
  check r

-- | What the generated wiring accepts as a handler of a form of type @f@:
-- @f -> IO ()@, @f -> sender -> IO ()@ or @f -> sender -> args -> IO ()@ where
-- the sender is a typed class (@Button@) or 'Component' and the arguments a
-- typed event type (@KeyArgs@) or the 'Event'.
class Handles h f where
  runHandler :: f -> h -> Event -> IO ()

instance Handles (f -> IO ()) f where
  runHandler f h _ = h f

instance IsComponent s => Handles (f -> s -> IO ()) f where
  runHandler f h ev = h f (fromComponent (eventSender ev))

instance (IsComponent s, FromEvent a) => Handles (f -> s -> a -> IO ()) f where
  runHandler f h ev = h f (fromComponent (eventSender ev)) (fromEvent ev)

-- ---------------------------------------------------------------------------
-- Other threads
-- ---------------------------------------------------------------------------

-- | Posts work to the user-interface thread from any thread.
newtype Sender = Sender (Ptr SenderRaw)

newSender :: App -> IO Sender
newSender (App a) = Sender <$> c_sender_new a

{-# NOINLINE jobPtr #-}
jobPtr :: FunPtr RawJobFn
jobPtr = unsafePerformIO $ mkJobFn $ \_ u -> do
  let sp = castPtrToStablePtr u
  job <- deRefStablePtr sp :: IO (IO ())
  freeStablePtr sp
  job `catch` \(e :: SomeException) -> hPutStrLn stderr ("ccl: unhandled exception in a posted job: " ++ show e)

-- | Runs an action on the user-interface thread, at its next message cycle.
post :: Sender -> IO () -> IO ()
post (Sender s) job = do
  sp <- newStablePtr job
  r <- c_sender_queue s jobPtr (castStablePtrToPtr sp)
  when (r < 0) (freeStablePtr sp)
  check r

-- | Runs work on a Haskell thread and then its continuation on the user-interface
-- thread.  Needs the threaded runtime (@-threaded@).
runBackground :: Sender -> IO a -> (a -> IO ()) -> IO ThreadId
runBackground s work done = forkIO $ do
  r <- try work
  case r of
    Right v -> post s (done v)
    Left (e :: SomeException) -> hPutStrLn stderr ("ccl: background work failed: " ++ show e)
