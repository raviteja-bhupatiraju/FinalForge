#include "doc/render.h"

namespace doc {

void Renderer::visit(Text& t) {}
void Renderer::visit(Emphasis& e) {}
void Renderer::visit(Link& l) {}
void Renderer::visit(Paragraph& p) {}
void Renderer::visit(Heading& h) {}
void Renderer::visit(CodeBlock& c) {}
void Renderer::visit(List& l) {}
void Renderer::visit(Document& d) {}
void HtmlRenderer::visit(Heading& h) {}
void Outline::visit(const Heading& h) {}

}  // namespace doc
