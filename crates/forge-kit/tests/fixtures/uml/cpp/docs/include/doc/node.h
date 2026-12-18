#pragma once
#include <memory>
#include <string>
#include <variant>
#include <vector>
#include <optional>

namespace doc {

class Visitor;
class ConstVisitor;
class Document;

class Node {
 public:
  virtual ~Node() = default;
  virtual void accept(Visitor& v) = 0;
  virtual void accept(ConstVisitor& v) const = 0;
  Node* parent() const { return parent_; }
  const std::vector<std::unique_ptr<Node>>& children() const { return children_; }
  template <typename T, typename... Args>
  T& emplace(Args&&... args);

 protected:
  Node* parent_ = nullptr;
  std::vector<std::unique_ptr<Node>> children_;
};

template <typename Derived, typename Base = Node>
class NodeImpl : public Base {
 public:
  void accept(Visitor& v) override;
  void accept(ConstVisitor& v) const override;
};

struct Span {
  std::size_t begin = 0, end = 0;
};

class Text;
class Paragraph;
class Heading;
class CodeBlock;
class List;

class Block : public Node {
 public:
  std::optional<Span> span;
};

class Inline : public Node {};

class Text final : public NodeImpl<Text, Inline> {
 public:
  std::string value;
};

class Emphasis : public NodeImpl<Emphasis, Inline> {
 public:
  bool strong = false;
};

class Link : public NodeImpl<Link, Inline> {
 public:
  std::string url, title;
};

class Paragraph : public NodeImpl<Paragraph, Block> {};

class Heading : public NodeImpl<Heading, Block> {
 public:
  int level = 1;
};

class CodeBlock : public NodeImpl<CodeBlock, Block> {
 public:
  std::string code;
  std::optional<std::string> language;
};

class List : public NodeImpl<List, Block> {
 public:
  bool ordered = false;
  std::vector<std::shared_ptr<Block>> items;
};

class Document : public NodeImpl<Document, Block> {
 public:
  std::string title;
  std::variant<std::monostate, std::string, int> meta;
};

class Visitor {
 public:
  virtual ~Visitor() = default;
  virtual void visit(Text&) = 0;
  virtual void visit(Emphasis&) = 0;
  virtual void visit(Link&) = 0;
  virtual void visit(Paragraph&) = 0;
  virtual void visit(Heading&) = 0;
  virtual void visit(CodeBlock&) = 0;
  virtual void visit(List&) = 0;
  virtual void visit(Document&) = 0;
};

class ConstVisitor {
 public:
  virtual ~ConstVisitor() = default;
  virtual void visit(const Text&) = 0;
  virtual void visit(const Heading&) = 0;
};

}  // namespace doc
