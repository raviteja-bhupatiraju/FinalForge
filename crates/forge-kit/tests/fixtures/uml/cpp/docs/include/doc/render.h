#pragma once
#include "node.h"
#include <iosfwd>
#include <sstream>
#include <unordered_map>

namespace doc {

class Renderer : public Visitor {
 public:
  explicit Renderer(std::ostream& out) : out_(out) {}
  void visit(Text& t) override;
  void visit(Emphasis& e) override;
  void visit(Link& l) override;
  void visit(Paragraph& p) override;
  void visit(Heading& h) override;
  void visit(CodeBlock& c) override;
  void visit(List& l) override;
  void visit(Document& d) override;

 protected:
  std::ostream& out_;
  int depth_ = 0;
};

class HtmlRenderer : public Renderer {
 public:
  using Renderer::Renderer;
  void visit(Heading& h) override;
 private:
  std::unordered_map<std::string, std::string> escapes_;
};

class Outline : public ConstVisitor {
 public:
  struct Entry {
    int level;
    std::string title;
    const Heading* node;
  };
  void visit(const Text&) override {}
  void visit(const Heading& h) override;
  const std::vector<Entry>& entries() const { return entries_; }
 private:
  std::vector<Entry> entries_;
};

}  // namespace doc
