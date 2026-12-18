package codec

import (
	"encoding/json"
	"io"
)

type Codec interface {
	Encode(w io.Writer, v any) error
	Decode(r io.Reader, v any) error
	ContentType() string
}

type JSON struct{ Indent string }

type Gob struct{}

func (JSON) ContentType() string                    { return "application/json" }
func (j JSON) Encode(w io.Writer, v any) error      { return json.NewEncoder(w).Encode(v) }
func (j JSON) Decode(r io.Reader, v any) error      { return json.NewDecoder(r).Decode(v) }
func (*Gob) ContentType() string                    { return "application/gob" }
func (*Gob) Encode(w io.Writer, v any) error        { return nil }
func (*Gob) Decode(r io.Reader, v any) error        { return nil }

// Registry of codecs by content type.
type Registry struct {
	codecs map[string]Codec
	def    Codec
}
