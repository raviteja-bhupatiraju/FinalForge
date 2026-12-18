# Craw grammar

This page is the formal grammar of the Craw programming language in Extended Backus-Naur Form (EBNF). The language itself is described in the [language reference](craw-language.markdown).

## Lexical Structure

### Identifiers and Literals
- `IDENT`: `[a-zA-Z_][a-zA-Z0-9_]*`
- `NUMBER`: `[0-9]+`
- `FLOAT`: `[0-9]+\.[0-9]+`
- `STRING`: `"[^"]*"`
- `FSTRING`: `f"[^"]*"`
- `SHELL`: `` `[^`]*` ``
- `OPERATOR`: Custom Unicode symbols or standard operator sequences.

### Keywords
`def`, `return`, `if`, `else`, `then`, `data`, `class`, `extends`, `with`, `match`, `case`, `in`, `for`, `copyclosure`, `addpattern`, `where`, `global`, `nonlocal`, `lambda`, `struct`, `trait`, `impl`, `from`, `select`, `orderby`, `ascending`, `descending`, `import`, `yield`, `while`, `break`, `continue`, `not`, `and`, `or`, `is`, `operator`, `template`, `macro`, `to`, `until`, `gen`, `use`, `as`.

---

## Grammar

### Program
```ebnf
program = { stmt } EOF ;
```

### Statements
```ebnf
stmt = return_stmt
     | break_stmt
     | continue_stmt
     | yield_stmt
     | global_stmt
     | nonlocal_stmt
     | passthrough_stmt
     | native_import_stmt
     | module_import_stmt
     | use_stmt
     | if_stmt
     | while_stmt
     | match_for_stmt
     | for_stmt
     | match_stmt
     | macro_def
     | func_def
     | template_def
     | class_def
     | data_def
     | struct_def
     | trait_def
     | impl_block
     | operator_stmt
     | index_assign
     | augmented_assign
     | assign
     | expr ;

return_stmt = "return" expr ;
break_stmt = "break" ;
continue_stmt = "continue" ;
yield_stmt = "yield" expr ;
global_stmt = "global" IDENT { "," IDENT } ;
nonlocal_stmt = "nonlocal" IDENT { "," IDENT } ;
passthrough_stmt = STRING "rust:" ; (* Blocks of Rust code handled by lexer *)
(* Python's import forms (README §8). `from` paths may be relative; a
   `std`/`core`/`alloc` path that names no `.craw` module is a native Rust
   `use`. *)
native_import_stmt = "from" from_path "import" ( "*"
                                                | "(" import_items [ "," ] ")"
                                                | import_items ) ;
from_path          = { "." | ".." } module_path | ( "." | ".." ) { "." | ".." } ;
import_items       = import_item { "," import_item } ;
import_item        = IDENT [ "as" IDENT ] ;
module_import_stmt = "import" dotted_as { "," dotted_as } ;
dotted_as          = module_path [ "as" IDENT ] ;
module_path        = IDENT { "." IDENT } ;
use_stmt = "use" rust_path [ "as" IDENT ] ;
rust_path = IDENT { "::" ( IDENT | "*" | "{" IDENT { "," IDENT } "}" ) } ;

if_stmt = "if" expr ":" block ;
while_stmt = "while" expr ":" block ;
for_stmt = "for" pattern "in" expr ":" block ;
match_for_stmt = "match" "for" pattern "in" expr ":" block ;

match_stmt = "match" expr ":" NEWLINE INDENT { case_clause } DEDENT ;
case_clause = "case" pattern [ "if" expr ] ":" block ;

macro_def = "macro" IDENT "(" [ IDENT { "," IDENT } ] ")" block ;

func_def = { func_prefix } "def" func_name "(" [ func_params ] ")" [ "->" type ] func_body
         | "gen" func_name "(" [ func_params ] ")" [ "->" type ] func_body ;
func_prefix = "copyclosure" | "addpattern" | "yield" | "gen" ;
func_name = IDENT | "(" IDENT any_operator IDENT ")" ;
func_params = ( param_entry | "*" IDENT ) { "," ( param_entry | "*" IDENT ) } ;
param_entry = pattern [ "=" expr ] ;
func_body = ":" block | "=" expr ;

template_def = "template" IDENT "(" [ IDENT { "," IDENT } ] ")" block ;

class_def = ( "component" [ "class" ] | "class" ) IDENT [ "(" [ IDENT { "," IDENT } ] ")" ]
            [ "extends" IDENT [ "(" [ expr { "," expr } ] ")" ] ]
            [ "with" IDENT { "," IDENT } ] class_block ;
class_block = ":" NEWLINE INDENT { class_member } DEDENT ;
class_member = property_def | event_def | stmt ;
(* `component`, `published`, `property`, `event`, `get` and `set` are
   contextual: ordinary identifiers everywhere else. *)
property_def = [ "published" ] "property" IDENT
               ( [ ":" type ] [ "=" expr ]
               | ":" NEWLINE INDENT accessor { accessor } DEDENT ) ;
accessor = "get" block | "set" "(" IDENT ")" block ;
event_def = "event" IDENT [ "(" [ IDENT { "," IDENT } ] ")" ] ;

data_def = "data" IDENT "(" [ data_field { "," data_field } ] ")" ;
data_field = IDENT [ ":" type ] [ "=" expr ] ;

struct_def = "struct" IDENT ":" NEWLINE INDENT { IDENT ":" type NEWLINE } DEDENT ;

trait_def = "trait" IDENT block ;

impl_block = "impl" [ type "for" ] type block ;

operator_stmt = "operator" OPERATOR [ "=" IDENT ] ;

index_assign = expr "[" expr "]" "=" expr ;
assign = pattern "=" expr ;
augmented_assign = ( IDENT | expr "." IDENT ) ( "+=" | "-=" | "*=" | "/=" | "**=" ) expr ;

block = NEWLINE INDENT stmt_list DEDENT | stmt ;
stmt_list = stmt { ( NEWLINE | ";" ) stmt } ;
```

### Expressions
```ebnf
expr = lambda
     | arrow_lambda
     | ternary
     | where_block
     | macro_call
     | query
     | formula
     | logical_or ;

lambda = ( "lambda" IDENT { "," IDENT } ":" expr )
       | ( "@" IDENT { "," IDENT } "->" expr ) ;

arrow_lambda = ( IDENT | "(" [ IDENT { "," IDENT } ] ")" ) "=>" expr ;

ternary = ( "if" expr "then" expr "else" expr )
        | ( logical_or "?" expr ":" expr )
        | ( logical_or "if" expr "else" expr ) ;

where_block = logical_or "where" ":" block ;

macro_call = "@" ( "." | IDENT ) [ "(" [ expr { "," expr } ] ")" ] [ expr ] ;

query = "from" IDENT "in" expr { query_clause } "select" expr ;
query_clause = ( "where" expr ) | ( "orderby" expr [ "ascending" | "descending" ] ) ;

formula = logical_or { "~" logical_or } ;

logical_or = logical_and { "or" logical_and } ;
logical_and = comparison { "and" comparison } ;

comparison = range { comp_op range } ;
comp_op = "==" | "!=" | "<" | "<=" | ">" | ">=" | "is" | "in" | "∈" | "∉" 
        | ".==" | ".!=" | ".<" | ".<=" | ".>" | ".>=" | OPERATOR ;

range = additive { ( "to" | "until" ) additive } ;

additive = multiplicative { ( "+" | "-" | ".+" | ".-" ) multiplicative } ;

multiplicative = none_coalesce { ( "*" | "/" | "÷" | "%" | "**" | ".*" | "./" | ".%" | implicit_mul ) none_coalesce } ;
implicit_mul = ; (* empty, triggered by number followed by expression *)

none_coalesce = pipe { "??" pipe } ;

pipe = composition { pipe_op composition } ;
pipe_op = "|>" | "|*>" | "|**>" | "|?>" | "|?*>" | "|?**>" | "<|" | "<*|" | "<**|" | "<?|" | "<?*|" | "<?**|" ;

composition = unary { ( ".." | "..*>" | "..?>" | "..*>" | "..>" | "∘" ) unary } ;

unary = [ "-" | "not" | "√" | "∑" | "∏" ] postfix ;

postfix = primary { postfix_op } ;
postfix_op = "(" [ call_args ] ")" 
           | "[" ( expr | slice ) "]" 
           | "." ( IDENT | "(" [ call_args ] ")" )
           | "?" "." IDENT
           | "$" "(" [ partial_args ] ")" ;

call_args = call_arg { "," call_arg } ;
call_arg = [ IDENT "=" ] expr | "*" expr ;

partial_args = [ expr | "_" ] { "," [ expr | "_" ] } ;

primary = NUMBER | FLOAT | STRING | FSTRING | SHELL | IDENT | "_" | "." IDENT | "." | "$" "[" expr "]" | OPERATOR 
        | "s{" [ expr_list ] "}" | "f{" [ expr_list ] "}" | "m{" [ expr_list ] "}" 
        | "(|" [ expr_list ] "|)"
        | "None" | "True" | "False"
        | "(" expr ")"
        | "[" [ expr_list | comprehension | array_literal ] "]"
        | "{" [ dict_items ] "}" ;

expr_list = expr { "," expr } [ "," ] ;
comprehension = expr "for" pattern "in" expr ;
array_literal = hcat_row { ";" hcat_row } ;
hcat_row = expr { expr } ;

dict_items = expr ":" expr { "," expr ":" expr } [ "," ] ;

slice = [ expr ] ":" [ expr ] [ ":" [ expr ] ] ;
```

### Patterns and Types
```ebnf
pattern = IDENT [ ":" type ]
        | "_"
        | "(" pattern { "," pattern } ")"
        | "[" pattern { "," pattern } "]"
        | IDENT { "." IDENT } "(" [ pattern { "," pattern } ] ")"  (* `mod.Point(x, y)` *)
        | "*" IDENT                                              (* rest of a list *)
        | CONST (* NUMBER, FLOAT, STRING, True, False, None *)
        | STRING "+" IDENT
        | "(" expr ")" "->" pattern ;

type = "i32" | "Int" | "str" | "String" | "Dynamic" | IDENT | IDENT "<" type { "," type } ">" ;
```

---

## Related pages

- [Language reference](craw-language.markdown)
- [Diagnostic codes](craw-diagnostics.markdown)
